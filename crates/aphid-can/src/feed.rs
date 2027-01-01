//! The messages of one kind from another unit, without repeated ones.

use crate::AliveCounter;
use ecu_core::{Duration, Heartbeat, HeartbeatStatus, Instant};

/// A message with the alive counter it was sent with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Numbered<T> {
    pub message: T,
    pub counter: AliveCounter,
}

/// A [`Heartbeat`] that takes only new messages. One with the alive counter
/// of the message before it is old content sent again, and counts as
/// missing.
///
/// Keep one `Feed` for each kind of message and sender, because each has a
/// counter of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Feed<T> {
    heartbeat: Heartbeat<T>,
    counter: Option<AliveCounter>,
}

impl<T> Feed<T> {
    /// A feed that starts at wake, `now`. `first` and `timeout` are those of
    /// [`Heartbeat::new`].
    pub const fn new(now: Instant, first: Option<Duration>, timeout: Duration) -> Self {
        Self {
            heartbeat: Heartbeat::new(now, first, timeout),
            counter: None,
        }
    }

    /// Takes a decoded message that arrived at `now`, unless it repeats the
    /// one before it. Returns whether the message was new.
    pub fn receive(&mut self, now: Instant, received: Numbered<T>) -> bool {
        let before = self.counter.replace(received.counter);
        let new = before != Some(received.counter);
        if new {
            self.heartbeat.receive(now, received.message);
        }
        new
    }

    /// The last new message, while the sender is present at `now`.
    pub fn latest(&self, now: Instant) -> Option<&T> {
        self.heartbeat.latest(now)
    }

    /// Whether the sender still sends new messages at `now`.
    pub fn status(&self, now: Instant) -> HeartbeatStatus {
        self.heartbeat.status(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Duration = Duration::from_millis(500);
    const TIMEOUT: Duration = Duration::from_millis(100);

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn numbered(message: u8, count: u8) -> Numbered<u8> {
        Numbered {
            message,
            counter: AliveCounter::new(count),
        }
    }

    #[test]
    fn the_first_message_counts_whatever_its_counter() {
        for count in 0..16 {
            let mut feed = Feed::new(ms(0), None, TIMEOUT);
            feed.receive(ms(10), numbered(7, count));

            assert_eq!(feed.latest(ms(10)), Some(&7));
        }
    }

    #[test]
    fn a_counter_that_advances_keeps_the_sender_present() {
        let mut feed = Feed::new(ms(0), None, TIMEOUT);
        // Past 15, where the counter starts over.
        for count in 0..40 {
            let now = ms(u32::from(count) * 50);
            feed.receive(now, numbered(count, count));

            assert_eq!(feed.latest(now), Some(&count));
            assert_eq!(feed.status(now), HeartbeatStatus::Present);
        }
    }

    #[test]
    fn a_repeated_counter_counts_as_missing() {
        let mut feed = Feed::new(ms(0), None, TIMEOUT);
        assert!(feed.receive(ms(0), numbered(1, 3)));
        for now in (10..=100).step_by(10) {
            assert!(!feed.receive(ms(now), numbered(2, 3)));
        }

        assert_eq!(feed.latest(ms(99)), Some(&1));
        assert_eq!(feed.latest(ms(100)), None);
        assert_eq!(feed.status(ms(100)), HeartbeatStatus::Lost);
    }

    #[test]
    fn a_new_counter_after_repeats_counts_again() {
        let mut feed = Feed::new(ms(0), None, TIMEOUT);
        feed.receive(ms(0), numbered(1, 3));
        feed.receive(ms(150), numbered(1, 3));
        feed.receive(ms(200), numbered(2, 4));

        assert_eq!(feed.latest(ms(200)), Some(&2));
    }

    #[test]
    fn the_first_message_has_its_own_deadline() {
        let feed = Feed::<u8>::new(ms(0), Some(FIRST), TIMEOUT);

        assert_eq!(feed.status(ms(499)), HeartbeatStatus::Waiting);
        assert_eq!(feed.status(ms(500)), HeartbeatStatus::Missing);
    }
}
