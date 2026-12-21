//! Tracks whether another unit still sends valid messages.

use crate::filter::Timeout;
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
///
/// It looks only at when messages arrive, not at what they say. Feed it
/// only messages that decoded and passed their checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Heartbeat {
    first: Option<Timeout>,
    timeout: Duration,
    last: Option<Timeout>,
}

impl Heartbeat {
    /// A heartbeat that starts at wake, `now`. With `first` set to `None`
    /// the other unit may stay silent until its first message; it is only
    /// lost after that.
    pub const fn new(now: Instant, first: Option<Duration>, timeout: Duration) -> Self {
        Self {
            first: match first {
                Some(first) => Some(Timeout::started(now, first)),
                None => None,
            },
            timeout,
            last: None,
        }
    }

    /// Records a valid message that arrived at `now`.
    pub fn receive(&mut self, now: Instant) {
        self.last = Some(Timeout::started(now, self.timeout));
    }

    /// The status at `now`.
    pub fn status(&self, now: Instant) -> HeartbeatStatus {
        match (self.last, self.first) {
            (Some(last), _) if last.is_expired(now) => HeartbeatStatus::Lost,
            (Some(_), _) => HeartbeatStatus::Present,
            (None, Some(first)) if first.is_expired(now) => HeartbeatStatus::Missing,
            (None, _) => HeartbeatStatus::Waiting,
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
        let heartbeat = Heartbeat::new(ms(1000), Some(delay(500)), delay(100));

        assert_eq!(heartbeat.status(ms(1000)), HeartbeatStatus::Waiting);
        assert_eq!(heartbeat.status(ms(1499)), HeartbeatStatus::Waiting);
        assert_eq!(heartbeat.status(ms(1500)), HeartbeatStatus::Missing);
    }

    #[test]
    fn a_message_in_time_makes_it_present() {
        let mut heartbeat = Heartbeat::new(ms(0), Some(delay(500)), delay(100));

        heartbeat.receive(ms(499));
        assert_eq!(heartbeat.status(ms(500)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(598)), HeartbeatStatus::Present);
    }

    #[test]
    fn silence_for_the_timeout_makes_it_lost() {
        let mut heartbeat = Heartbeat::new(ms(0), Some(delay(500)), delay(100));

        heartbeat.receive(ms(10));
        assert_eq!(heartbeat.status(ms(109)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(110)), HeartbeatStatus::Lost);
    }

    #[test]
    fn a_message_after_the_deadline_makes_it_present() {
        let mut heartbeat = Heartbeat::new(ms(0), Some(delay(500)), delay(100));

        assert_eq!(heartbeat.status(ms(600)), HeartbeatStatus::Missing);
        heartbeat.receive(ms(600));
        assert_eq!(heartbeat.status(ms(600)), HeartbeatStatus::Present);
    }

    #[test]
    fn without_a_first_deadline_it_waits_forever() {
        let mut heartbeat = Heartbeat::new(ms(0), None, delay(100));

        assert_eq!(heartbeat.status(ms(60_000)), HeartbeatStatus::Waiting);
        heartbeat.receive(ms(60_000));
        assert_eq!(heartbeat.status(ms(60_100)), HeartbeatStatus::Lost);
    }

    #[test]
    fn it_works_across_the_wrap_of_the_clock() {
        let mut heartbeat = Heartbeat::new(ms(u32::MAX - 200), Some(delay(500)), delay(100));

        heartbeat.receive(ms(u32::MAX - 50));
        assert_eq!(heartbeat.status(ms(48)), HeartbeatStatus::Present);
        assert_eq!(heartbeat.status(ms(49)), HeartbeatStatus::Lost);
    }
}
