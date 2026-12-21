//! Filters over time. Each takes `now` on every call and keeps no clock of
//! its own, so the period it is called at does not change its delays.

use crate::time::{Duration, Instant};

/// Follows a boolean input once the input has held a new value for a
/// delay. The delay to become true and the delay to become false are set
/// apart, so the same filter debounces a switch (both delays) and confirms
/// a fault condition (a delay to become true, none to become false).
///
/// The input counts as held from the first call that sees the new value.
/// A delay of zero follows the input on that call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Debounce {
    output: bool,
    rise: Duration,
    fall: Duration,
    /// When the input was first seen different from the output.
    changed_at: Option<Instant>,
}

impl Debounce {
    /// A filter whose output starts at `initial`. The output becomes true
    /// after the input has been true for `rise`, and false after it has
    /// been false for `fall`.
    pub const fn new(initial: bool, rise: Duration, fall: Duration) -> Self {
        Self {
            output: initial,
            rise,
            fall,
            changed_at: None,
        }
    }

    /// Feeds the input at `now` and returns the filtered output.
    pub fn update(&mut self, now: Instant, input: bool) -> bool {
        if input == self.output {
            self.changed_at = None;
            return self.output;
        }

        let since = *self.changed_at.get_or_insert(now);
        let delay = if input { self.rise } else { self.fall };
        if now - since >= delay {
            self.output = input;
            self.changed_at = None;
        }
        self.output
    }

    /// The output as of the last update.
    pub const fn output(&self) -> bool {
        self.output
    }
}

/// Expires when it has not been restarted for its period, for example when
/// another unit has sent nothing for 100 ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Timeout {
    period: Duration,
    restarted_at: Instant,
}

impl Timeout {
    /// A timeout that runs from `now`. Use the wake time to require a first
    /// message within the period.
    pub const fn started(now: Instant, period: Duration) -> Self {
        Self {
            period,
            restarted_at: now,
        }
    }

    /// Starts the period again from `now`, typically when a valid message
    /// arrives.
    pub fn restart(&mut self, now: Instant) {
        self.restarted_at = now;
    }

    /// True once a whole period has passed at `now` without a restart.
    pub fn is_expired(&self, now: Instant) -> bool {
        now - self.restarted_at >= self.period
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
    fn debounce_rises_after_the_input_held_for_the_delay() {
        let mut filter = Debounce::new(false, delay(100), delay(0));

        assert!(!filter.update(ms(1000), true));
        assert!(!filter.update(ms(1090), true));
        assert!(!filter.update(ms(1099), true));
        assert!(filter.update(ms(1100), true));
        assert!(filter.output());
    }

    #[test]
    fn debounce_falls_after_the_input_held_for_the_delay() {
        let mut filter = Debounce::new(true, delay(0), delay(50));

        assert!(filter.update(ms(0), false));
        assert!(filter.update(ms(49), false));
        assert!(!filter.update(ms(50), false));
    }

    #[test]
    fn a_zero_delay_follows_at_once() {
        let mut filter = Debounce::new(false, delay(0), delay(0));

        assert!(filter.update(ms(5), true));
        assert!(!filter.update(ms(5), false));
    }

    #[test]
    fn a_bounce_restarts_the_delay() {
        let mut filter = Debounce::new(false, delay(100), delay(100));

        assert!(!filter.update(ms(0), true));
        assert!(!filter.update(ms(90), true));
        assert!(!filter.update(ms(95), false));
        assert!(!filter.update(ms(100), true));
        assert!(!filter.update(ms(190), true));
        assert!(filter.update(ms(200), true));
    }

    #[test]
    fn a_fault_condition_clears_without_delay() {
        let mut filter = Debounce::new(false, delay(100), delay(0));

        filter.update(ms(0), true);
        assert!(filter.update(ms(100), true));
        assert!(!filter.update(ms(110), false));
        // It has to hold for the whole delay again.
        assert!(!filter.update(ms(120), true));
        assert!(filter.update(ms(220), true));
    }

    #[test]
    fn debounce_holds_with_the_longest_delay() {
        let mut filter = Debounce::new(false, Duration::MAX, delay(0));

        assert!(!filter.update(ms(0), true));
        assert!(!filter.update(ms(u32::MAX - 1), true));
        assert!(filter.update(ms(u32::MAX), true));
    }

    #[test]
    fn debounce_across_the_wrap() {
        let mut filter = Debounce::new(false, delay(100), delay(0));

        assert!(!filter.update(ms(u32::MAX - 49), true));
        assert!(!filter.update(ms(49), true));
        assert!(filter.update(ms(50), true));
    }

    #[test]
    fn timeout_expires_after_its_period() {
        let timeout = Timeout::started(ms(1000), delay(100));

        assert!(!timeout.is_expired(ms(1000)));
        assert!(!timeout.is_expired(ms(1099)));
        assert!(timeout.is_expired(ms(1100)));
        assert!(timeout.is_expired(ms(5000)));
    }

    #[test]
    fn a_restart_holds_the_timeout_off() {
        let mut timeout = Timeout::started(ms(0), delay(100));

        for now in (0..1000).step_by(10) {
            timeout.restart(ms(now));
            assert!(!timeout.is_expired(ms(now + 10)));
        }
        assert!(timeout.is_expired(ms(1090)));
    }

    #[test]
    fn a_restart_after_expiry_recovers() {
        let mut timeout = Timeout::started(ms(0), delay(100));

        assert!(timeout.is_expired(ms(200)));
        timeout.restart(ms(200));
        assert!(!timeout.is_expired(ms(200)));
    }

    #[test]
    fn a_zero_period_is_always_expired() {
        let timeout = Timeout::started(ms(10), Duration::ZERO);

        assert!(timeout.is_expired(ms(10)));
    }

    #[test]
    fn timeout_across_the_wrap() {
        let timeout = Timeout::started(ms(u32::MAX - 49), delay(100));

        assert!(!timeout.is_expired(ms(u32::MAX)));
        assert!(!timeout.is_expired(ms(49)));
        assert!(timeout.is_expired(ms(50)));
    }

    /// A restart just before the wrap holds the timeout off past it.
    #[test]
    fn a_restart_before_the_wrap() {
        let mut timeout = Timeout::started(ms(0), delay(100));

        timeout.restart(ms(u32::MAX - 9));
        assert!(!timeout.is_expired(ms(89)));
        assert!(timeout.is_expired(ms(90)));
    }
}
