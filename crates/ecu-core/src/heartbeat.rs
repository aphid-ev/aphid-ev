//! Tracks whether another unit still sends valid messages.

use crate::filter::Timeout;
use crate::fresh::Fresh;
use crate::time::{Duration, Instant};

/// Whether another unit is sending, from the valid messages it has sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum HeartbeatStatus {
    /// Nothing has arrived yet, and the deadline for the first message has
    /// not passed.
    Waiting,
    /// A valid message has arrived within the timeout.
    Present,
    /// Nothing arrived before the deadline for the first message.
    Missing,
    /// Messages arrived, then stopped for the timeout.
    Lost,
}

/// The messages from another unit, which has to send its first valid
/// message within `first` of wake, and then one at least every `timeout`.
/// It keeps the last message, and [`Heartbeat::latest`] returns it only
/// while the unit is present.
///
/// It does not check what a message says. Feed it only messages that
/// decoded and passed their checks. Use `Heartbeat<()>` to track a unit
/// without keeping its messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Heartbeat<T = ()> {
    first: Option<Timeout>,
    latest: Fresh<T>,
}

impl<T> Heartbeat<T> {
    /// A heartbeat that starts at wake, `now`. With `first` set to `None`
    /// the other unit may stay silent until its first message; it is only
    /// lost after that.
    pub const fn new(now: Instant, first: Option<Duration>, timeout: Duration) -> Self {
        Self {
            first: match first {
                Some(first) => Some(Timeout::started(now, first)),
                None => None,
            },
            latest: Fresh::new(timeout),
        }
    }

    /// Records a valid message that arrived at `now`.
    pub fn receive(&mut self, now: Instant, message: T) {
        self.latest.set(now, message);
    }

    /// The last message, while the unit is present at `now`.
    pub fn latest(&self, now: Instant) -> Option<&T> {
        self.latest.get(now)
    }

    /// The status at `now`.
    pub fn status(&self, now: Instant) -> HeartbeatStatus {
        if self.latest.get(now).is_some() {
            HeartbeatStatus::Present
        } else if self.latest.has_value() {
            HeartbeatStatus::Lost
        } else if self.first.is_some_and(|first| first.is_expired(now)) {
            HeartbeatStatus::Missing
        } else {
            HeartbeatStatus::Waiting
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn delay(millis: u32) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn it_waits_for_the_first_message() {
        let heartbeat = Heartbeat::<()>::new(ms(1000), Some(delay(500)), delay(100));

        assert_eq!(heartbeat.status(ms(1000)), HeartbeatStatus::Waiting);
        assert_eq!(heartbeat.status(ms(1499)), HeartbeatStatus::Waiting);
        assert_eq!(heartbeat.status(ms(1500)), HeartbeatStatus::Missing);
    }

    #[test]
    fn a_message_in_time_makes_it_present() {
        let mut heartbeat = Heartbeat::<()>::new(ms(0), Some(delay(500)), delay(100));

        heartbeat.receive(ms(499), ());
        assert_eq!(heartbeat.status(ms(500)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(598)), HeartbeatStatus::Present);
    }

    #[test]
    fn silence_for_the_timeout_makes_it_lost() {
        let mut heartbeat = Heartbeat::<()>::new(ms(0), Some(delay(500)), delay(100));

        heartbeat.receive(ms(10), ());
        assert_eq!(heartbeat.status(ms(109)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(110)), HeartbeatStatus::Lost);
    }

    #[test]
    fn a_message_after_the_deadline_makes_it_present() {
        let mut heartbeat = Heartbeat::<()>::new(ms(0), Some(delay(500)), delay(100));

        assert_eq!(heartbeat.status(ms(600)), HeartbeatStatus::Missing);
        heartbeat.receive(ms(600), ());
        assert_eq!(heartbeat.status(ms(600)), HeartbeatStatus::Present);
    }

    #[test]
    fn without_a_first_deadline_it_waits_forever() {
        let mut heartbeat = Heartbeat::<()>::new(ms(0), None, delay(100));

        assert_eq!(heartbeat.status(ms(60_000)), HeartbeatStatus::Waiting);
        heartbeat.receive(ms(60_000), ());
        assert_eq!(heartbeat.status(ms(60_100)), HeartbeatStatus::Lost);
    }

    #[test]
    fn the_latest_message_is_only_given_while_present() {
        let mut heartbeat = Heartbeat::new(ms(0), Some(delay(500)), delay(100));
        assert_eq!(heartbeat.latest(ms(0)), None);

        heartbeat.receive(ms(10), 1);
        heartbeat.receive(ms(20), 2);
        assert_eq!(heartbeat.latest(ms(119)), Some(&2));
        assert_eq!(heartbeat.latest(ms(120)), None);
        assert_eq!(heartbeat.status(ms(120)), HeartbeatStatus::Lost);
    }

    #[test]
    fn it_works_across_the_wrap_of_the_clock() {
        let mut heartbeat = Heartbeat::<()>::new(ms(u32::MAX - 200), Some(delay(500)), delay(100));

        heartbeat.receive(ms(u32::MAX - 50), ());
        assert_eq!(heartbeat.status(ms(48)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(49)), HeartbeatStatus::Lost);
    }
}
