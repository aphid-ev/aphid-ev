//! A received value that is only used while it is recent.

use crate::filter::Timeout;
use crate::time::{Duration, Instant};

/// The last value received and when it arrived. [`Fresh::get`] returns it
/// only within `timeout` of its arrival, so a value that has stopped
/// arriving cannot be used by mistake.
///
/// For a value that arrives in parts, such as cell voltages multiplexed
/// over several frames, keep one `Fresh` per part: each part has its own
/// age.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Fresh<T> {
    timeout: Duration,
    latest: Option<(T, Timeout)>,
}

impl<T> Fresh<T> {
    /// Holds no value until the first [`Fresh::set`].
    pub const fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            latest: None,
        }
    }

    /// Stores `value`, received at `now`.
    pub fn set(&mut self, now: Instant, value: T) {
        self.latest = Some((value, Timeout::started(now, self.timeout)));
    }

    /// The value, if it arrived less than the timeout before `now`.
    pub fn get(&self, now: Instant) -> Option<&T> {
        match &self.latest {
            Some((value, age)) if !age.is_expired(now) => Some(value),
            _ => None,
        }
    }

    /// Whether a value has ever been set, recent or not.
    pub const fn has_value(&self) -> bool {
        self.latest.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    #[test]
    fn it_holds_nothing_at_first() {
        let fresh = Fresh::<u8>::new(Duration::from_millis(100));

        assert_eq!(fresh.get(ms(0)), None);
        assert!(!fresh.has_value());
    }

    #[test]
    fn a_value_is_used_until_its_timeout() {
        let mut fresh = Fresh::new(Duration::from_millis(100));
        fresh.set(ms(1_000), 7);

        assert_eq!(fresh.get(ms(1_000)), Some(&7));
        assert_eq!(fresh.get(ms(1_099)), Some(&7));
        assert_eq!(fresh.get(ms(1_100)), None);
        assert!(fresh.has_value());
    }

    #[test]
    fn a_new_value_replaces_the_old_one_and_its_age() {
        let mut fresh = Fresh::new(Duration::from_millis(100));
        fresh.set(ms(0), 1);
        fresh.set(ms(90), 2);

        assert_eq!(fresh.get(ms(150)), Some(&2));
    }

    #[test]
    fn it_works_across_the_wrap_of_the_clock() {
        let mut fresh = Fresh::new(Duration::from_millis(100));
        fresh.set(ms(u32::MAX - 50), 3);

        assert_eq!(fresh.get(ms(48)), Some(&3));
        assert_eq!(fresh.get(ms(49)), None);
    }
}
