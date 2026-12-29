//! The charge out of the battery.

use ecu_core::Milliamperes;

/// Adds up the string current from the start of the BMS. Positive out of
/// the battery.
///
/// Only the difference between two values has a meaning, because the counter
/// starts from zero after every wake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChargeCounter {
    /// In µA·s, which is 1 mA for 1 ms, so that adding rounds nothing. At
    /// 640 A, where the amplifier clips, it lasts for 450 years.
    microampere_seconds: i64,
}

impl ChargeCounter {
    pub const fn new() -> Self {
        Self {
            microampere_seconds: 0,
        }
    }

    /// Adds `current` for one millisecond.
    pub fn add_millisecond(&mut self, current: Milliamperes) {
        self.microampere_seconds = self
            .microampere_seconds
            .saturating_add(i64::from(current.get()));
    }

    pub const fn as_microampere_seconds(self) -> i64 {
        self.microampere_seconds
    }

    /// The charge in A·s that has left the battery since the counter was
    /// `before`.
    pub fn ampere_seconds_since(self, before: Self) -> f32 {
        let difference = self
            .microampere_seconds
            .saturating_sub(before.microampere_seconds);
        difference as f32 / 1_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_current_adds_up_with_its_sign() {
        let mut counter = ChargeCounter::new();
        for _ in 0..1_000 {
            counter.add_millisecond(Milliamperes::new(100_000));
        }
        assert_eq!(counter.as_microampere_seconds(), 100_000_000);

        for _ in 0..3_000 {
            counter.add_millisecond(Milliamperes::new(-50_000));
        }
        assert_eq!(counter.as_microampere_seconds(), -50_000_000);
    }

    /// An hour of 1 mA.
    #[test]
    fn a_small_current_does_not_round_away() {
        for current in [1, -1] {
            let mut counter = ChargeCounter::new();
            for _ in 0..3_600_000 {
                counter.add_millisecond(Milliamperes::new(current));
            }

            let expected = i64::from(current) * 3_600_000;
            assert_eq!(counter.as_microampere_seconds(), expected);
        }
    }
}
