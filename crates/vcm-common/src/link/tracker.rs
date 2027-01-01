//! Whether a message on the link shows that the other MCU still sends and
//! still receives.

use super::{Header, LINK_TIMEOUT, SEND_PERIOD, Sequence};

/// How many of our own sequence numbers an echo may be behind and still
/// count as current: the messages sent in one [`LINK_TIMEOUT`].
const CURRENT_ECHO: u16 = {
    let frames = LINK_TIMEOUT.as_millis() / SEND_PERIOD.as_millis();
    assert!(frames > 0 && frames < 0x8000);
    frames as u16
};

/// Numbers the messages one MCU sends, and decides which messages from the
/// other MCU count. [`Link`](super::Link) wraps it with the other MCU's
/// heartbeat.
///
/// A message whose sequence number is after the last one received is new.
/// Its sequence number becomes the echo in the next message sent, whatever
/// it echoes itself, so that both ends start echoing at wake.
///
/// A new message counts when its echo
/// - is one of the numbers this end sent in the last [`LINK_TIMEOUT`], so
///   the other MCU still receives, and
/// - is after the echo of the last message that counted, so the other
///   MCU's receive path is not stuck.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(super) struct Tracker {
    /// The sequence number of the last message sent.
    sent: Option<Sequence>,
    /// The sequence number of the last new message received.
    received: Option<Sequence>,
    /// The echo of the last message that counted.
    counted_echo: Option<Sequence>,
}

impl Tracker {
    /// The link at wake, before anything is sent or received.
    pub const fn new() -> Self {
        Self {
            sent: None,
            received: None,
            counted_echo: None,
        }
    }

    /// Forgets what the other MCU has sent, so that its numbers may begin again.
    /// Our own go on, so an echo from before this is still found to be old.
    pub fn forget_other(&mut self) {
        self.received = None;
        self.counted_echo = None;
    }

    /// The header for the next message to send.
    pub fn send(&mut self) -> Header {
        let sequence = self.sent.map_or(Sequence::ZERO, Sequence::next);
        self.sent = Some(sequence);
        Header {
            sequence,
            echo: self.received,
        }
    }

    /// Takes the header of a received message, and returns whether the
    /// message counts.
    pub fn accept(&mut self, header: Header) -> bool {
        let new = self
            .received
            .is_none_or(|received| header.sequence.is_after(received));
        if !new {
            return false;
        }
        self.received = Some(header.sequence);

        let Some(echo) = header.echo else {
            return false;
        };
        let current = self
            .sent
            .is_some_and(|sent| sent.since(echo) < CURRENT_ECHO);
        let advanced = self
            .counted_echo
            .is_none_or(|counted| echo.is_after(counted));
        if !(current && advanced) {
            return false;
        }

        self.counted_echo = Some(echo);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ends that exchange `steps` messages each, and the number of
    /// messages from each that counted. `deliver` says whether `a`'s
    /// message at a given step reaches `b`.
    fn exchange(
        a: &mut Tracker,
        b: &mut Tracker,
        steps: u32,
        deliver: impl Fn(u32) -> bool,
    ) -> (u32, u32) {
        let mut counted = (0, 0);
        for step in 0..steps {
            let to_b = a.send();
            let to_a = b.send();
            if deliver(step) && b.accept(to_b) {
                counted.0 += 1;
            }
            if a.accept(to_a) {
                counted.1 += 1;
            }
        }
        counted
    }

    #[test]
    fn two_ends_that_exchange_messages_count_each_one() {
        let mut a = Tracker::new();
        let mut b = Tracker::new();
        // The first messages carry no echo yet.
        assert_eq!(exchange(&mut a, &mut b, 1, |_| true), (0, 0));
        assert_eq!(exchange(&mut a, &mut b, 100, |_| true), (100, 100));
    }

    #[test]
    fn a_message_without_an_echo_does_not_count() {
        let mut link = Tracker::new();
        link.send();

        let header = Header {
            sequence: Sequence::ZERO,
            echo: None,
        };
        assert!(!link.accept(header));
    }

    #[test]
    fn a_message_without_an_echo_is_echoed() {
        let mut link = Tracker::new();
        let header = Header {
            sequence: Sequence::new(42),
            echo: None,
        };
        link.accept(header);

        assert_eq!(link.send().echo, Some(Sequence::new(42)));
    }

    #[test]
    fn an_echo_of_a_number_never_sent_does_not_count() {
        let mut link = Tracker::new();
        link.send();

        let header = Header {
            sequence: Sequence::ZERO,
            echo: Some(Sequence::new(1)),
        };
        assert!(!link.accept(header));
    }

    #[test]
    fn an_echo_older_than_the_timeout_does_not_count() {
        let mut link = Tracker::new();
        for _ in 0..=CURRENT_ECHO {
            link.send();
        }

        let stale = Header {
            sequence: Sequence::ZERO,
            echo: Some(Sequence::ZERO),
        };
        assert!(!link.accept(stale));
        let current = Header {
            sequence: Sequence::new(1),
            echo: Some(Sequence::new(1)),
        };
        assert!(link.accept(current));
    }

    #[test]
    fn a_repeated_message_does_not_count() {
        let mut link = Tracker::new();
        link.send();
        link.send();
        let header = Header {
            sequence: Sequence::new(7),
            echo: Some(Sequence::ZERO),
        };

        assert!(link.accept(header));
        assert!(!link.accept(header));
    }

    #[test]
    fn an_end_that_sends_but_does_not_receive_stops_counting() {
        let mut a = Tracker::new();
        let mut b = Tracker::new();
        exchange(&mut a, &mut b, 50, |_| true);

        // From now on nothing from `a` reaches `b`. `b` still sends, but its
        // echo stops at the last message it received, which counts once
        // more.
        let (to_b, to_a) = exchange(&mut a, &mut b, 20, |_| false);
        assert_eq!((to_b, to_a), (0, 1));
    }

    #[test]
    fn the_sequence_and_the_echo_cross_the_wrap() {
        let mut a = Tracker::new();
        let mut b = Tracker::new();
        a.sent = Some(Sequence::new(u16::MAX - 20));
        b.sent = Some(Sequence::new(u16::MAX - 10));
        exchange(&mut a, &mut b, 1, |_| true);

        assert_eq!(exchange(&mut a, &mut b, 100, |_| true), (100, 100));
        assert!(a.sent.is_some_and(|sent| sent.get() < 100));
        assert!(b.sent.is_some_and(|sent| sent.get() < 100));
    }
}
