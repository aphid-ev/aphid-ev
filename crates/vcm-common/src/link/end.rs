//! One MCU's end of the link.

use super::tracker::Tracker;
use super::{Header, LINK_TIMEOUT, Message};
use ecu_core::{Duration, Heartbeat, HeartbeatStatus, Instant};

/// One MCU's end of the link, receiving messages of type `R` from the
/// other MCU. It numbers the messages this MCU sends, keeps the last
/// message from the other MCU that counted, and tracks whether the other
/// MCU is still there.
///
/// A message counts when it is new and echoes a recent message from this
/// end; see the `firmware` wiki page under "Sequence numbers". The other
/// MCU is lost when no message has counted for [`LINK_TIMEOUT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Link<R> {
    tracker: Tracker,
    other: Heartbeat<R>,
}

impl<R: Message> Link<R> {
    /// The link at wake, `now`. The other MCU has to send its first message
    /// that counts within `first`, or it is missing. With `first` set to
    /// `None` it may take its time, and is only lost once it has been
    /// present.
    pub const fn new(now: Instant, first: Option<Duration>) -> Self {
        Self {
            tracker: Tracker::new(),
            other: Heartbeat::new(now, first, LINK_TIMEOUT),
        }
    }

    /// The header for the next message to send.
    pub fn send(&mut self) -> Header {
        self.tracker.send()
    }

    /// Takes a message from the other MCU that arrived at `now`, decoded
    /// and with a good CRC. It is kept if it counts, and dropped otherwise.
    pub fn receive(&mut self, now: Instant, message: R) {
        if self.tracker.accept(message.header()) {
            self.other.receive(now, message);
        }
    }

    /// Starts to wait for the other MCU again, as if it had not sent anything.
    /// `first` is as in [`Link::new`]. An MCU that has reset begins its numbers at zero, and
    /// its messages count only after this.
    ///
    /// Call it once after the other MCU is lost, and not in every step: the
    /// first message of the other MCU has to be echoed before the next counts.
    pub fn wait_again(&mut self, now: Instant, first: Option<Duration>) {
        self.tracker.forget_other();
        self.other = Heartbeat::new(now, first, LINK_TIMEOUT);
    }

    /// The last message that counted, while the other MCU is present at
    /// `now`.
    pub fn latest(&self, now: Instant) -> Option<&R> {
        self.other.latest(now)
    }

    /// Whether the other MCU is there at `now`.
    pub fn status(&self, now: Instant) -> HeartbeatStatus {
        self.other.status(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{MainToSupervisor, Sequence, SupervisorToMain};

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    /// The main MCU's end and the supervisor's end, exchanging one message
    /// each every 10 ms from `from` up to and including `to`.
    fn exchange(
        main: &mut Link<SupervisorToMain>,
        supervisor: &mut Link<MainToSupervisor>,
        from: u32,
        to: u32,
    ) {
        for now in (from..=to).step_by(10) {
            let to_supervisor = MainToSupervisor {
                header: main.send(),
                safe_power_request: true,
                ..MainToSupervisor::default()
            };
            let to_main = SupervisorToMain {
                header: supervisor.send(),
                ..SupervisorToMain::default()
            };
            supervisor.receive(ms(now), to_supervisor);
            main.receive(ms(now), to_main);
        }
    }

    #[test]
    fn two_ends_keep_each_other_present() {
        let mut main = Link::new(ms(0), Some(LINK_TIMEOUT));
        let mut supervisor = Link::new(ms(0), None);
        exchange(&mut main, &mut supervisor, 0, 1_000);

        assert_eq!(main.status(ms(1_000)), HeartbeatStatus::Present);
        assert_eq!(supervisor.status(ms(1_000)), HeartbeatStatus::Present);
        assert!(
            supervisor
                .latest(ms(1_000))
                .is_some_and(|m| m.safe_power_request)
        );
    }

    #[test]
    fn the_other_end_is_lost_when_nothing_counts_for_the_timeout() {
        let mut main = Link::new(ms(0), Some(LINK_TIMEOUT));
        let mut supervisor = Link::new(ms(0), None);
        exchange(&mut main, &mut supervisor, 0, 500);

        assert_eq!(supervisor.status(ms(599)), HeartbeatStatus::Present);
        assert_eq!(supervisor.status(ms(600)), HeartbeatStatus::Lost);
        assert_eq!(supervisor.latest(ms(600)), None);
    }

    #[test]
    fn without_a_first_deadline_the_other_end_may_take_its_time() {
        let main = Link::<SupervisorToMain>::new(ms(0), Some(LINK_TIMEOUT));
        let supervisor = Link::<MainToSupervisor>::new(ms(0), None);

        assert_eq!(main.status(ms(100)), HeartbeatStatus::Missing);
        assert_eq!(supervisor.status(ms(60_000)), HeartbeatStatus::Waiting);
    }

    #[test]
    fn an_end_that_has_reset_counts_only_after_the_other_waits_again() {
        let mut main = Link::new(ms(0), Some(LINK_TIMEOUT));
        let mut supervisor = Link::new(ms(0), None);
        exchange(&mut main, &mut supervisor, 0, 500);

        let mut main = Link::new(ms(1_000), None);
        exchange(&mut main, &mut supervisor, 1_000, 1_200);
        assert_eq!(supervisor.status(ms(1_200)), HeartbeatStatus::Lost);

        supervisor.wait_again(ms(1_210), None);
        assert_eq!(supervisor.status(ms(1_210)), HeartbeatStatus::Waiting);
        exchange(&mut main, &mut supervisor, 1_210, 1_230);
        assert_eq!(supervisor.status(ms(1_230)), HeartbeatStatus::Present);
        assert_eq!(main.status(ms(1_230)), HeartbeatStatus::Present);
    }

    /// Its echo is from before, and the numbers of the supervisor have gone on.
    #[test]
    fn an_end_that_does_not_receive_does_not_count_after_a_new_wait() {
        let mut main = Link::new(ms(0), Some(LINK_TIMEOUT));
        let mut supervisor = Link::new(ms(0), None);
        exchange(&mut main, &mut supervisor, 0, 500);

        for now in (510..=1_000).step_by(10) {
            supervisor.send();
            if supervisor.status(ms(now)) == HeartbeatStatus::Lost {
                supervisor.wait_again(ms(now), None);
            }
            let message = MainToSupervisor {
                header: main.send(),
                ..MainToSupervisor::default()
            };
            supervisor.receive(ms(now), message);
        }
        assert_eq!(supervisor.status(ms(1_000)), HeartbeatStatus::Waiting);
    }

    #[test]
    fn a_message_that_does_not_count_is_not_kept() {
        let mut supervisor = Link::<MainToSupervisor>::new(ms(0), None);
        supervisor.send();
        let unknown_echo = MainToSupervisor {
            header: Header {
                sequence: Sequence::ZERO,
                echo: Some(Sequence::new(1_000)),
            },
            ..MainToSupervisor::default()
        };
        supervisor.receive(ms(0), unknown_echo);

        assert_eq!(supervisor.latest(ms(0)), None);
        assert_eq!(supervisor.status(ms(0)), HeartbeatStatus::Waiting);
    }
}
