//! Filters over time. Each takes `now` on every call and keeps no clock of
//! its own, so the period it is called at does not change its delays.

use core::ops::{Add, Mul, Sub};

use crate::time::{Duration, Instant};
use crate::units::Fraction;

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

/// Follows a quantity with a first-order lag, which smooths it: after one time
/// constant 63 % of a step is there, and after three 95 %.
///
/// The time constant is an argument of each update, so that it can be a
/// parameter or depend on which way the quantity goes.
///
/// The time constant is right within about 1 % when it is 3 to 100 times the
/// time between two updates. Above that the steps of [`Fraction`] make the
/// filter too fast, and below it the output reaches the input too early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LowPass<T> {
    output: T,
    /// The last update. `None` before the first one.
    updated: Option<Instant>,
}

impl<T> LowPass<T>
where
    T: Copy + Ord + Add<Output = T> + Sub<Output = T> + Mul<Fraction, Output = T>,
{
    /// A filter whose output starts at `initial`. Time counts from the first
    /// update, which does not change the output.
    pub const fn new(initial: T) -> Self {
        Self {
            output: initial,
            updated: None,
        }
    }

    /// Feeds the input at `now` and returns the filtered output. The output
    /// never passes the input.
    pub fn update(&mut self, now: Instant, input: T, constant: Duration) -> T {
        let elapsed = now - self.updated.unwrap_or(now);
        self.updated = Some(now);
        let left = Self::left_after(elapsed, constant);
        // The difference is never negative, so this is right for an unsigned
        // quantity too. It rounds down, so the output does reach the input.
        self.output = if self.output > input {
            input + (self.output - input) * left
        } else {
            input - (input - self.output) * left
        };
        self.output
    }

    /// Continues from `output`, for example when a limit that must not be
    /// delayed has changed it.
    pub const fn set(&mut self, output: T) {
        self.output = output;
    }

    /// The output as of the last update.
    pub const fn output(&self) -> T {
        self.output
    }

    /// The part of a step that is left after `elapsed`, e^(-t/T), as
    /// (2T - t) / (2T + t). Nothing is left from twice the time constant on.
    fn left_after(elapsed: Duration, constant: Duration) -> Fraction {
        let elapsed = u64::from(elapsed.as_millis());
        let twice = 2 * u64::from(constant.as_millis());
        let whole = u64::from(Fraction::ONE.as_hundredths_of_percent());
        let left = twice.saturating_sub(elapsed) * whole;
        // Without a time constant the output follows at once.
        let left = left.checked_div(twice + elapsed).unwrap_or(0);
        // At most the whole, so it fits.
        Fraction::from_hundredths_of_percent(u16::try_from(left).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{Milliamperes, Millivolts};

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

    /// The output `millis` after a step from `from` to `to`, updated every
    /// `period`, with a time constant of 100 ms.
    fn low_pass(from: i32, to: i32, period: usize, millis: u32) -> i32 {
        let mut filter = LowPass::new(Milliamperes::new(from));
        (0..=millis)
            .step_by(period)
            .map(|now| filter.update(ms(now), Milliamperes::new(to), delay(100)))
            .last()
            .unwrap()
            .get()
    }

    /// 1 - 1/e, 1 - 1/e² and 1 - 1/e³ of the step.
    #[test]
    fn low_pass_follows_with_its_time_constant() {
        for (millis, expected) in [(0, 0), (100, 63_212), (200, 86_466), (300, 95_021)] {
            for (from, to) in [(0, 100_000), (100_000, 0), (-50_000, 50_000)] {
                let gone = low_pass(from, to, 10, millis).abs_diff(from);
                assert!(gone.abs_diff(expected) < 200, "{millis}: {gone}");
            }
        }
    }

    #[test]
    fn low_pass_does_not_depend_on_the_period() {
        let reference = low_pass(0, 100_000, 10, 200);
        for period in [1, 5, 20, 50] {
            let output = low_pass(0, 100_000, period, 200);
            assert!(output.abs_diff(reference) < 1_000, "{period}: {output}");
        }
    }

    #[test]
    fn low_pass_reaches_the_input_and_never_passes_it() {
        for (from, to) in [(-7, 100_000), (100_000, -7)] {
            assert_eq!(low_pass(from, to, 10, 5_000), to);
        }
        // An update that comes much too late.
        assert_eq!(low_pass(0, 1_000, 5_000, 5_000), 1_000);
    }

    #[test]
    fn low_pass_of_an_unsigned_quantity() {
        for (from, to) in [(0, 1_000), (1_000, 0)] {
            let mut filter = LowPass::new(mv(from));
            filter.update(ms(0), mv(to), delay(50));
            // 90 / 110 of the step is left.
            let output = filter.update(ms(10), mv(to), delay(50));
            assert_eq!(output.abs_diff(mv(to)), mv(818));
            assert_eq!(filter.output(), output);
        }
    }

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    #[test]
    fn low_pass_without_a_time_constant_follows_at_once() {
        let mut filter = LowPass::new(mv(0));

        assert_eq!(filter.update(ms(0), mv(5), Duration::ZERO), mv(5));
        assert_eq!(filter.update(ms(10), mv(9), Duration::ZERO), mv(9));
    }

    #[test]
    fn low_pass_continues_from_a_set_output_across_the_wrap() {
        let mut filter = LowPass::new(mv(1_000));

        filter.update(ms(u32::MAX - 4), mv(1_000), delay(50));
        filter.set(mv(0));
        assert_eq!(filter.update(ms(5), mv(1_000), delay(50)), mv(182));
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
