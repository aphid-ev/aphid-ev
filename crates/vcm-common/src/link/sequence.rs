//! Sequence numbers that wrap.

use postcard::experimental::max_size::MaxSize;
use serde::{Deserialize, Serialize};

/// A 16-bit sequence number that wraps from `u16::MAX` to 0. Like
/// `ecu_core::Instant`, it has no order: [`Sequence::is_after`] compares
/// two numbers that are less than half the range apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Sequence(u16);

impl Sequence {
    pub const ZERO: Self = Self(0);

    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u16 {
        self.0
    }

    /// The number after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// How many numbers `self` is after `earlier`.
    pub const fn since(self, earlier: Self) -> u16 {
        self.0.wrapping_sub(earlier.0)
    }

    /// Whether `self` comes after `other`, within half the range.
    pub const fn is_after(self, other: Self) -> bool {
        let since = self.since(other);
        since != 0 && since < 0x8000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_wraps() {
        assert_eq!(Sequence::new(u16::MAX).next(), Sequence::ZERO);
    }

    #[test]
    fn a_later_number_is_after() {
        assert!(Sequence::new(2).is_after(Sequence::new(1)));
        assert!(!Sequence::new(1).is_after(Sequence::new(2)));
        assert!(!Sequence::new(1).is_after(Sequence::new(1)));
    }

    #[test]
    fn is_after_across_the_wrap() {
        assert!(Sequence::ZERO.is_after(Sequence::new(u16::MAX)));
        assert!(Sequence::new(5).is_after(Sequence::new(u16::MAX - 5)));
        assert!(!Sequence::new(u16::MAX).is_after(Sequence::ZERO));
        assert_eq!(Sequence::new(3).since(Sequence::new(u16::MAX)), 4);
    }

    #[test]
    fn half_the_range_away_is_not_after() {
        assert!(Sequence::new(0x7fff).is_after(Sequence::ZERO));
        assert!(!Sequence::new(0x8000).is_after(Sequence::ZERO));
    }
}
