//! Time in milliseconds since start.
//!
//! `Instant` and `Duration` are 32 bits, so the clock wraps after 49.7 days.
//! The difference between two instants wraps with it and stays right across
//! the wrap, as long as the interval itself is shorter than 49.7 days. The
//! firmware can therefore take the low 32 bits of a wider tick counter.
//!
//! For the same reason instants have no order: an instant just after the
//! wrap is later than one just before it. Compare the durations since an
//! instant instead.
//!
//! Arithmetic on time wraps like the clock: `later - earlier` is a
//! `Duration`, and `instant + duration` an `Instant`.

use core::ops::{Add, Sub};

/// A point in time, in milliseconds since the ECU started, modulo 2³².
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Instant(u32);

impl Instant {
    /// The start of time, when the ECU started.
    pub const ZERO: Self = Self(0);

    pub const fn from_millis(millis: u32) -> Self {
        Self(millis)
    }

    pub const fn as_millis(self) -> u32 {
        self.0
    }
}

/// The time `duration` after this instant, wrapping like the clock does.
impl Add<Duration> for Instant {
    type Output = Self;

    fn add(self, duration: Duration) -> Self {
        Self(self.0.wrapping_add(duration.0))
    }
}

/// The time `duration` before this instant, wrapping like the clock does.
impl Sub<Duration> for Instant {
    type Output = Self;

    fn sub(self, duration: Duration) -> Self {
        Self(self.0.wrapping_sub(duration.0))
    }
}

/// The time from `earlier` to this instant, correct across the wrap of the
/// clock. Only meaningful when `earlier` is at most 49.7 days back: an
/// `earlier` that is in fact later reads as a gap of almost 49.7 days.
impl Sub for Instant {
    type Output = Duration;

    fn sub(self, earlier: Self) -> Duration {
        Duration(self.0.wrapping_sub(earlier.0))
    }
}

/// A span of time in milliseconds, at most 49.7 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Duration(u32);

impl Duration {
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(u32::MAX);

    pub const fn from_millis(millis: u32) -> Self {
        Self(millis)
    }

    /// `secs` seconds, or `Duration::MAX` if that does not fit.
    pub const fn from_secs(secs: u32) -> Self {
        Self(secs.saturating_mul(1000))
    }

    pub const fn as_millis(self) -> u32 {
        self.0
    }

    /// In seconds, as in the standard library.
    pub const fn as_secs_f32(self) -> f32 {
        self.0 as f32 / 1_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_since_an_earlier_instant() {
        let start = Instant::from_millis(1_000);
        let later = Instant::from_millis(1_250);

        assert_eq!(later - start, Duration::from_millis(250));
        assert_eq!(start - start, Duration::ZERO);
    }

    #[test]
    fn duration_across_the_wrap() {
        let before = Instant::from_millis(u32::MAX - 9);
        let after = Instant::from_millis(10);

        assert_eq!(after - before, Duration::from_millis(20));
        assert_eq!(
            Instant::ZERO - Instant::from_millis(u32::MAX),
            Duration::from_millis(1)
        );
    }

    #[test]
    fn the_longest_duration() {
        let start = Instant::from_millis(1);
        let end = start + Duration::MAX;

        assert_eq!(end, Instant::ZERO);
        assert_eq!(end - start, Duration::MAX);
    }

    #[test]
    fn adding_wraps_like_the_clock() {
        let almost = Instant::from_millis(u32::MAX - 10);

        assert_eq!(
            almost + Duration::from_millis(10),
            Instant::from_millis(u32::MAX)
        );
        assert_eq!(almost + Duration::from_millis(11), Instant::ZERO);
        assert_eq!(
            almost + Duration::from_millis(100),
            Instant::from_millis(89)
        );
    }

    #[test]
    fn subtracting_a_duration_undoes_adding_it() {
        for start in [0, 5, u32::MAX] {
            let start = Instant::from_millis(start);
            let duration = Duration::from_millis(10);
            assert_eq!(start + duration - duration, start);
            assert_eq!(start - (start - duration), duration);
        }
    }

    #[test]
    fn seconds_saturate() {
        assert_eq!(Duration::from_secs(2), Duration::from_millis(2_000));
        assert_eq!(Duration::from_secs(u32::MAX), Duration::MAX);
    }

    #[test]
    fn seconds_in_floating_point() {
        assert_eq!(Duration::from_millis(1_250).as_secs_f32(), 1.25);
    }
}
