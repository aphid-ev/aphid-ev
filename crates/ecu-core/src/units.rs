//! Physical quantities as integer newtypes. The logic uses no floating
//! point, except in an estimate that nothing depends on for safety. The
//! conversions to `f32` are for that.
//!
//! Arithmetic on quantities saturates: `+`, `-` and `*` stop at the limits of
//! the type instead of panicking or wrapping. An unsigned subtraction in the
//! wrong order therefore gives zero, so compare two values with `abs_diff`.

use core::ops::{Add, Mul, Neg, Sub};

/// A voltage in millivolts. 32 bits reach 4 MV, above any pack voltage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Millivolts(u32);

impl Millivolts {
    pub const ZERO: Self = Self(0);

    pub const fn new(millivolts: u32) -> Self {
        Self(millivolts)
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    pub const fn as_volts(self) -> f32 {
        self.0 as f32 / 1_000.0
    }

    /// The size of the difference, whichever is larger.
    pub const fn abs_diff(self, other: Self) -> Self {
        Self(self.0.abs_diff(other.0))
    }
}

impl Add for Millivolts {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// The difference, or zero when `other` is larger.
impl Sub for Millivolts {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

/// `fraction` of this voltage, rounded down. Saturates when the fraction is
/// above one and the result does not fit.
impl Mul<Fraction> for Millivolts {
    type Output = Self;

    fn mul(self, fraction: Fraction) -> Self {
        let scaled = u64::from(self.0) * u64::from(fraction.0) / u64::from(Fraction::ONE.0);
        Self(u32::try_from(scaled).unwrap_or(u32::MAX))
    }
}

/// A voltage between two pins in microvolts. Signed, because either pin can
/// be the higher one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Microvolts(i32);

impl Microvolts {
    pub const fn new(microvolts: i32) -> Self {
        Self(microvolts)
    }

    pub const fn get(self) -> i32 {
        self.0
    }
}

/// A current in milliamperes. Signed, because a battery current flows both
/// ways; the crate that uses it says which way is positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Milliamperes(i32);

impl Milliamperes {
    pub const ZERO: Self = Self(0);

    pub const fn new(milliamperes: i32) -> Self {
        Self(milliamperes)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    pub const fn as_amperes(self) -> f32 {
        self.0 as f32 / 1_000.0
    }

    /// The size of the current, whichever way it flows.
    pub const fn unsigned_abs(self) -> u32 {
        self.0.unsigned_abs()
    }
}

impl Add for Milliamperes {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl Sub for Milliamperes {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

/// `fraction` of this current, rounded toward zero. Saturates when the
/// fraction is above one and the result does not fit.
impl Mul<Fraction> for Milliamperes {
    type Output = Self;

    fn mul(self, fraction: Fraction) -> Self {
        let scaled = i64::from(self.0) * i64::from(fraction.0) / i64::from(Fraction::ONE.0);
        let saturated = scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        Self(i32::try_from(saturated).unwrap_or(i32::MAX))
    }
}

/// A torque in millinewton metres. Signed, because a motor turns both ways;
/// positive is forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MillinewtonMetres(i32);

impl MillinewtonMetres {
    pub const ZERO: Self = Self(0);

    pub const fn new(millinewton_metres: i32) -> Self {
        Self(millinewton_metres)
    }

    pub const fn from_newton_metres(newton_metres: i16) -> Self {
        // Always fits: the largest is 32 767 000.
        Self(newton_metres as i32 * 1_000)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    /// The size of the torque, whichever way it turns.
    pub const fn unsigned_abs(self) -> u32 {
        self.0.unsigned_abs()
    }
}

impl Add for MillinewtonMetres {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl Sub for MillinewtonMetres {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl Neg for MillinewtonMetres {
    type Output = Self;

    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

/// `fraction` of this torque, rounded toward zero. Saturates when the fraction
/// is above one and the result does not fit.
impl Mul<Fraction> for MillinewtonMetres {
    type Output = Self;

    fn mul(self, fraction: Fraction) -> Self {
        let scaled = i64::from(self.0) * i64::from(fraction.0) / i64::from(Fraction::ONE.0);
        let saturated = scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        Self(i32::try_from(saturated).unwrap_or(i32::MAX))
    }
}

/// A fraction of full scale, in steps of 0.01 %: 10 000 is the whole.
///
/// A ratio of two measurements can exceed the whole, for example a sensor
/// output shorted to a higher voltage than its supply, so values above
/// [`Fraction::ONE`] are allowed, up to 655.35 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Fraction(u16);

impl Fraction {
    pub const ZERO: Self = Self(0);
    /// Full scale, 100 %.
    pub const ONE: Self = Self(10_000);
    pub const MAX: Self = Self(u16::MAX);

    /// A fraction in steps of 0.01 %.
    pub const fn from_hundredths_of_percent(hundredths: u16) -> Self {
        Self(hundredths)
    }

    /// A whole number of percent, saturating at [`Fraction::MAX`].
    pub const fn from_percent(percent: u16) -> Self {
        Self(percent.saturating_mul(100))
    }

    pub const fn as_hundredths_of_percent(self) -> u16 {
        self.0
    }

    /// `part` as a fraction of `whole`, rounded down and saturating at
    /// [`Fraction::MAX`]. `None` when `whole` is zero.
    pub const fn of(part: Millivolts, whole: Millivolts) -> Option<Self> {
        if whole.0 == 0 {
            return None;
        }
        let ratio = part.0 as u64 * Self::ONE.0 as u64 / whole.0 as u64;
        if ratio > u16::MAX as u64 {
            Some(Self::MAX)
        } else {
            Some(Self(ratio as u16))
        }
    }

    /// How far `value` has come on the way from `from` up to `to`, all three in
    /// the same unit: zero at or below `from`, and one at or above `to`.
    /// Rounded down.
    pub const fn progress(value: u16, from: u16, to: u16) -> Self {
        if value >= to {
            Self::ONE
        } else if value <= from {
            Self::ZERO
        } else {
            // Here `from` < `value` < `to`, so it is below one.
            let part = (value - from) as u32 * Self::ONE.0 as u32;
            Self((part / (to - from) as u32) as u16)
        }
    }

    /// The fraction this is short of the whole: 30 % gives 70 %. Zero above
    /// the whole.
    pub const fn complement(self) -> Self {
        Self(Self::ONE.0.saturating_sub(self.0))
    }

    pub const fn abs_diff(self, other: Self) -> Self {
        Self(self.0.abs_diff(other.0))
    }
}

impl Add for Fraction {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// A fraction of a fraction, rounded down and saturating at [`Fraction::MAX`].
impl Mul for Fraction {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        let scaled = u32::from(self.0) * u32::from(other.0) / u32::from(Self::ONE.0);
        Self(u16::try_from(scaled).unwrap_or(u16::MAX))
    }
}

/// How many times larger one quantity is than another, in thousandths, such
/// as the turns of a gear's input shaft for each turn of its output. Reaches
/// 65.535, where a [`Fraction`] stops at 6.5535 and has finer steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Ratio(u16);

impl Ratio {
    pub const fn from_thousandths(thousandths: u16) -> Self {
        Self(thousandths)
    }

    pub const fn as_thousandths(self) -> u16 {
        self.0
    }
}

/// A length in millimetres, up to 65 m.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Millimetres(u16);

impl Millimetres {
    pub const fn new(millimetres: u16) -> Self {
        Self(millimetres)
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// How far the car has driven, in metres. It adds up to 4.29 million km and
/// stays there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Distance(u32);

impl Distance {
    pub const ZERO: Self = Self(0);

    pub const fn from_metres(metres: u32) -> Self {
        Self(metres)
    }

    /// Saturates at the largest distance.
    pub const fn from_kilometres(kilometres: u32) -> Self {
        Self(kilometres.saturating_mul(1_000))
    }

    pub const fn as_metres(self) -> u32 {
        self.0
    }

    /// Whole kilometres, as an odometer shows them.
    pub const fn as_kilometres(self) -> u32 {
        self.0 / 1_000
    }
}

impl Add for Distance {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// A speed of the car in 0.1 km/h, without a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Speed(u16);

impl Speed {
    pub const ZERO: Self = Self(0);

    pub const fn from_deci_kmh(deci_kmh: u16) -> Self {
        Self(deci_kmh)
    }

    /// A whole number of km/h, saturating at the largest speed.
    pub const fn from_kmh(kmh: u16) -> Self {
        Self(kmh.saturating_mul(10))
    }

    pub const fn as_deci_kmh(self) -> u16 {
        self.0
    }

    /// See [`Fraction::progress`].
    pub const fn progress(self, from: Self, to: Self) -> Fraction {
        Fraction::progress(self.0, from.0, to.0)
    }
}

/// A change of speed in mm/s², which reaches 2147 km/s². Signed; the code that
/// uses it says which way is positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Acceleration(i32);

impl Acceleration {
    pub const ZERO: Self = Self(0);

    pub const fn from_millimetres_per_second_squared(value: i32) -> Self {
        Self(value)
    }

    pub const fn as_millimetres_per_second_squared(self) -> i32 {
        self.0
    }
}

impl Add for Acceleration {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// A power in 10 W, which reaches 327 kW. Signed, because a battery is both
/// discharged and charged; the crate that uses it says which way is positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Power(i16);

impl Power {
    pub const ZERO: Self = Self(0);

    pub const fn from_decawatts(decawatts: i16) -> Self {
        Self(decawatts)
    }

    pub const fn as_decawatts(self) -> i16 {
        self.0
    }
}

/// The worst-case size of each unit in postcard, so that a wire format
/// built from units can size its buffers from its types.
#[cfg(feature = "postcard")]
mod max_size {
    use super::{Fraction, Milliamperes, Millivolts};
    use postcard::experimental::max_size::MaxSize;

    impl MaxSize for Millivolts {
        const POSTCARD_MAX_SIZE: usize = u32::POSTCARD_MAX_SIZE;
    }

    impl MaxSize for Milliamperes {
        const POSTCARD_MAX_SIZE: usize = i32::POSTCARD_MAX_SIZE;
    }

    impl MaxSize for Fraction {
        const POSTCARD_MAX_SIZE: usize = u16::POSTCARD_MAX_SIZE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    #[test]
    fn millivolts_saturate() {
        assert_eq!(mv(2000) + mv(3000), mv(5000));
        assert_eq!(mv(5000) - mv(500), mv(4500));
        assert_eq!(mv(u32::MAX) + mv(1), mv(u32::MAX));
        assert_eq!(mv(1) - mv(2), Millivolts::ZERO);
        assert_eq!(mv(500).abs_diff(mv(4500)), mv(4000));
        assert_eq!(mv(4500).abs_diff(mv(500)), mv(4000));
    }

    #[test]
    fn floating_point_values() {
        assert_eq!(mv(4_125).as_volts(), 4.125);
        assert_eq!(Milliamperes::new(-1_500).as_amperes(), -1.5);
    }

    #[test]
    fn scaling_a_voltage() {
        assert_eq!(mv(5000) * Fraction::from_percent(10), mv(500));
        assert_eq!(mv(5000) * Fraction::ONE, mv(5000));
        assert_eq!(mv(5000) * Fraction::ZERO, Millivolts::ZERO);
        // 1 mV at 99.99 % rounds down.
        assert_eq!(
            mv(1) * Fraction::from_hundredths_of_percent(9_999),
            Millivolts::ZERO
        );
        assert_eq!(mv(u32::MAX) * Fraction::ONE, mv(u32::MAX));
        assert_eq!(mv(u32::MAX) * Fraction::MAX, mv(u32::MAX));
    }

    #[test]
    fn milliamperes_saturate_both_ways() {
        let ma = Milliamperes::new;

        assert_eq!(ma(-1000) + ma(1500), ma(500));
        assert_eq!(ma(1000) - ma(1500), ma(-500));
        assert_eq!(ma(i32::MAX) + ma(1), ma(i32::MAX));
        assert_eq!(ma(i32::MIN) - ma(1), ma(i32::MIN));
        assert_eq!(ma(-1500).unsigned_abs(), 1500);
        assert_eq!(ma(i32::MIN).unsigned_abs(), 2_147_483_648);
    }

    #[test]
    fn torque_from_newton_metres() {
        let nm = MillinewtonMetres::from_newton_metres;

        assert_eq!(nm(210), MillinewtonMetres::new(210_000));
        assert_eq!(nm(-10).get(), -10_000);
        assert_eq!(nm(-10).unsigned_abs(), 10_000);
        assert_eq!(nm(i16::MIN).get(), -32_768_000);
    }

    #[test]
    fn scaling_a_current() {
        let ma = Milliamperes::new;

        assert_eq!(ma(-20_000) * Fraction::from_percent(25), ma(-5_000));
        // Rounds toward zero both ways.
        assert_eq!(ma(3) * Fraction::from_percent(50), ma(1));
        assert_eq!(ma(-3) * Fraction::from_percent(50), ma(-1));
        assert_eq!(ma(i32::MAX) * Fraction::MAX, ma(i32::MAX));
        assert_eq!(ma(i32::MIN) * Fraction::MAX, ma(i32::MIN));
    }

    #[test]
    fn torques_saturate_both_ways() {
        let mnm = MillinewtonMetres::new;

        assert_eq!(mnm(-1000) + mnm(1500), mnm(500));
        assert_eq!(mnm(1000) - mnm(1500), mnm(-500));
        assert_eq!(-mnm(1000), mnm(-1000));
        assert_eq!(mnm(i32::MAX) + mnm(1), mnm(i32::MAX));
        assert_eq!(mnm(i32::MIN) - mnm(1), mnm(i32::MIN));
        assert_eq!(-mnm(i32::MIN), mnm(i32::MAX));
    }

    #[test]
    fn a_distance_in_metres_and_kilometres() {
        let metres = Distance::from_metres;

        assert_eq!(metres(1_999).as_kilometres(), 1);
        assert_eq!(Distance::from_kilometres(2), metres(2_000));
        assert_eq!(Distance::from_kilometres(u32::MAX), metres(u32::MAX));
        assert_eq!(metres(1_500) + metres(600), metres(2_100));
        assert_eq!(metres(u32::MAX) + metres(1), metres(u32::MAX));
    }

    #[test]
    fn a_speed_in_km_h() {
        assert_eq!(Speed::from_kmh(90), Speed::from_deci_kmh(900));
        assert_eq!(Speed::from_kmh(u16::MAX), Speed::from_deci_kmh(u16::MAX));
        let half = Speed::from_deci_kmh(75).progress(Speed::from_kmh(5), Speed::from_kmh(10));
        assert_eq!(half, Fraction::from_percent(50));
    }

    #[test]
    fn scaling_a_torque() {
        let nm = MillinewtonMetres::from_newton_metres;

        assert_eq!(nm(-40) * Fraction::from_percent(25), nm(-10));
        // Rounds toward zero both ways.
        let odd = MillinewtonMetres::new;
        assert_eq!(odd(3) * Fraction::from_percent(50), odd(1));
        assert_eq!(odd(-3) * Fraction::from_percent(50), odd(-1));
        assert_eq!(odd(i32::MAX) * Fraction::MAX, odd(i32::MAX));
        assert_eq!(odd(i32::MIN) * Fraction::MAX, odd(i32::MIN));
    }

    #[test]
    fn scaling_a_fraction() {
        let percent = Fraction::from_percent;

        assert_eq!(percent(50) * percent(50), percent(25));
        assert_eq!(percent(30) * Fraction::ONE, percent(30));
        assert_eq!(Fraction::MAX * Fraction::MAX, Fraction::MAX);
    }

    #[test]
    fn progress_stops_at_both_ends() {
        for (value, percent) in [(0, 0), (50, 0), (75, 25), (100, 50), (150, 100), (999, 100)] {
            assert_eq!(
                Fraction::progress(value, 50, 150),
                Fraction::from_percent(percent),
                "{value}"
            );
        }
        // Without a way to go it is a step.
        assert_eq!(Fraction::progress(49, 50, 50), Fraction::ZERO);
        assert_eq!(Fraction::progress(50, 50, 50), Fraction::ONE);
        assert_eq!(Fraction::progress(u16::MAX - 1, 0, u16::MAX).0, 9_999);
    }

    #[test]
    fn a_voltage_as_a_fraction_of_another() {
        assert_eq!(
            Fraction::of(mv(500), mv(5000)),
            Some(Fraction::from_percent(10))
        );
        assert_eq!(Fraction::of(mv(5000), mv(5000)), Some(Fraction::ONE));
        assert_eq!(
            Fraction::of(Millivolts::ZERO, mv(5000)),
            Some(Fraction::ZERO)
        );
        // 1/3 rounds down to 33.33 %.
        assert_eq!(
            Fraction::of(mv(1), mv(3)),
            Some(Fraction::from_hundredths_of_percent(3_333))
        );
    }

    #[test]
    fn a_fraction_of_nothing_is_none() {
        assert_eq!(Fraction::of(mv(500), Millivolts::ZERO), None);
        assert_eq!(Fraction::of(Millivolts::ZERO, Millivolts::ZERO), None);
    }

    /// An output shorted to 12 V while the supply reads 5 V.
    #[test]
    fn a_fraction_above_the_whole() {
        assert_eq!(
            Fraction::of(mv(12_000), mv(5000)),
            Some(Fraction::from_percent(240))
        );
        assert_eq!(Fraction::of(mv(u32::MAX), mv(1)), Some(Fraction::MAX));
        assert_eq!(Fraction::of(mv(6_554), mv(1_000)), Some(Fraction::MAX));
        assert_eq!(
            Fraction::of(mv(6_553), mv(1_000)),
            Some(Fraction::from_hundredths_of_percent(65_530))
        );
    }

    #[test]
    fn percent_saturates() {
        assert_eq!(Fraction::from_percent(100), Fraction::ONE);
        assert_eq!(
            Fraction::from_percent(655),
            Fraction::from_hundredths_of_percent(65_500)
        );
        assert_eq!(Fraction::from_percent(656), Fraction::MAX);
    }

    #[test]
    fn complement() {
        assert_eq!(
            Fraction::from_percent(30).complement(),
            Fraction::from_percent(70)
        );
        assert_eq!(Fraction::ONE.complement(), Fraction::ZERO);
        assert_eq!(Fraction::MAX.complement(), Fraction::ZERO);
    }

    #[test]
    fn fraction_arithmetic_saturates() {
        assert_eq!(
            Fraction::from_percent(10) + Fraction::from_percent(5),
            Fraction::from_percent(15)
        );
        assert_eq!(Fraction::MAX + Fraction::ONE, Fraction::MAX);
        assert_eq!(
            Fraction::from_percent(10).abs_diff(Fraction::from_percent(90)),
            Fraction::from_percent(80)
        );
    }
}
