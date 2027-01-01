//! The accelerator as both MCUs read it: the board's dividers, from the
//! `vcm-electrical` wiki page, and the supervisor's fixed limits, from the
//! `supervisor-firmware` wiki page.
//!
//! The checks compare the voltages at the sensor, so ACCEL 1, ACCEL 2 and
//! the sensor supply may each have their own divider.

use crate::link::Accelerator;
use aphid_can::vcm::AcceleratorVoltages;
use ecu_core::{Fraction, Millivolts};

/// The reference of both MCUs' ADCs, VADC. A pin at or above it reads full
/// scale.
pub const ADC_FULL_SCALE: Millivolts = Millivolts::new(3_300);

/// A resistor divider in front of an ADC pin: `top` from the input to the
/// pin and `bottom` from the pin to ground, in ohms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Divider {
    top: u32,
    bottom: u32,
}

impl Divider {
    pub const fn new(top: u32, bottom: u32) -> Self {
        Self { top, bottom }
    }

    /// The voltage at the input for a voltage at the pin, rounded to the
    /// nearest millivolt.
    pub const fn at_input(self, pin: Millivolts) -> Millivolts {
        Self::scale(
            pin,
            self.top as u64 + self.bottom as u64,
            self.bottom as u64,
        )
    }

    /// The voltage at the pin for a voltage at the input, rounded to the
    /// nearest millivolt.
    pub const fn at_pin(self, input: Millivolts) -> Millivolts {
        Self::scale(
            input,
            self.bottom as u64,
            self.top as u64 + self.bottom as u64,
        )
    }

    /// `value` times `numerator` over `denominator`, rounded to the nearest
    /// millivolt and saturated.
    const fn scale(value: Millivolts, numerator: u64, denominator: u64) -> Millivolts {
        if denominator == 0 {
            return Millivolts::new(u32::MAX);
        }
        let scaled = (value.get() as u64 * numerator + denominator / 2) / denominator;
        if scaled > u32::MAX as u64 {
            Millivolts::new(u32::MAX)
        } else {
            Millivolts::new(scaled as u32)
        }
    }
}

/// The divider of ACCEL 1 and ACCEL 2: 22 kΩ over 33 kΩ, a ratio of 0.6.
pub const SIGNAL_DIVIDER: Divider = Divider::new(22_000, 33_000);
/// The divider of the sensor supply: 33 kΩ over 33 kΩ, a ratio of 0.5. Full
/// scale is above the supply's upper limit, so a short to the battery reads
/// as out of range.
pub const SUPPLY_DIVIDER: Divider = Divider::new(33_000, 33_000);

impl Accelerator {
    /// The readings at the ADC pins scaled back to the sensor.
    pub const fn at_sensor(&self) -> Self {
        Self {
            signal1: SIGNAL_DIVIDER.at_input(self.signal1),
            signal2: SIGNAL_DIVIDER.at_input(self.signal2),
            supply: SUPPLY_DIVIDER.at_input(self.supply),
        }
    }

    /// The readings at the ADC pins for voltages at the sensor.
    pub const fn at_pins(&self) -> Self {
        Self {
            signal1: SIGNAL_DIVIDER.at_pin(self.signal1),
            signal2: SIGNAL_DIVIDER.at_pin(self.signal2),
            supply: SUPPLY_DIVIDER.at_pin(self.supply),
        }
    }

    /// For readings at the ADC pins, whether a signal is outside its window or
    /// the two signals do not add up to the supply. Without a supply the
    /// signals have no meaning, so a supply of 0 V makes them implausible.
    pub fn signal_implausible(&self) -> bool {
        let readings = self.at_sensor();
        let supply = readings.supply;
        let outside = |signal: Millivolts| {
            Fraction::of(signal, supply)
                .is_none_or(|share| share < SIGNAL_MIN || share > SIGNAL_MAX)
        };
        let sum = readings.signal1 + readings.signal2;

        outside(readings.signal1)
            || outside(readings.signal2)
            || sum.abs_diff(supply) > supply * SUM_TOLERANCE
    }

    /// For readings at the ADC pins, whether the supply is outside its
    /// tolerance.
    pub fn supply_out_of_range(&self) -> bool {
        self.at_sensor().supply.abs_diff(SUPPLY_NOMINAL) > SUPPLY_NOMINAL * SUPPLY_TOLERANCE
    }

    /// For readings at the ADC pins, whether ACCEL 1 is below [`RELEASED`].
    pub fn is_below_released_limit(&self) -> bool {
        let readings = self.at_sensor();
        readings.signal1 < readings.supply * RELEASED
    }

    /// For readings at the ADC pins, whether both the signals and the supply
    /// are within their limits.
    pub fn is_plausible(&self) -> bool {
        !self.signal_implausible() && !self.supply_out_of_range()
    }
}

/// The voltages at the sensor for readings at the ADC pins, as the VCM sends them
/// in its live data.
impl From<&Accelerator> for AcceleratorVoltages {
    fn from(pins: &Accelerator) -> Self {
        let Accelerator {
            signal1,
            signal2,
            supply,
        } = pins.at_sensor();
        Self {
            signal1,
            signal2,
            supply,
        }
    }
}

/// A signal below this share of the supply means an open wire.
pub const SIGNAL_MIN: Fraction = Fraction::from_percent(5);
/// A signal above this share of the supply means a short to the supply.
pub const SIGNAL_MAX: Fraction = Fraction::from_percent(95);
/// How far ACCEL 1 and ACCEL 2 added together may differ from the supply,
/// as a share of the supply.
pub const SUM_TOLERANCE: Fraction = Fraction::from_percent(10);
/// The sensor supply the VCM provides, at the sensor.
pub const SUPPLY_NOMINAL: Millivolts = Millivolts::new(5_000);
/// How far the supply may be from [`SUPPLY_NOMINAL`], as a share of it.
pub const SUPPLY_TOLERANCE: Fraction = Fraction::from_percent(10);
/// The pedal counts as released while ACCEL 1 is below this share of the
/// supply. The sensor rests at 10 %.
pub const RELEASED: Fraction = Fraction::from_percent(20);

#[cfg(test)]
mod tests {
    use super::*;

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    /// The figures on the `vcm-electrical` wiki page.
    #[test]
    fn the_signal_divider_scales_by_0_6() {
        assert_eq!(SIGNAL_DIVIDER.at_pin(mv(500)), mv(300));
        assert_eq!(SIGNAL_DIVIDER.at_pin(mv(4_500)), mv(2_700));
        assert_eq!(SIGNAL_DIVIDER.at_input(mv(300)), mv(500));
        assert_eq!(SIGNAL_DIVIDER.at_input(mv(2_700)), mv(4_500));
    }

    #[test]
    fn the_supply_divider_reads_5_v_as_2_5_v() {
        assert_eq!(SUPPLY_DIVIDER.at_pin(mv(5_000)), mv(2_500));
        assert_eq!(SUPPLY_DIVIDER.at_input(mv(2_500)), mv(5_000));
    }

    #[test]
    fn full_scale_of_the_supply_is_6_6_v() {
        assert_eq!(SUPPLY_DIVIDER.at_input(ADC_FULL_SCALE), mv(6_600));
    }

    #[test]
    fn readings_convert_both_ways() {
        let sensor = Accelerator {
            signal1: mv(500),
            signal2: mv(4_500),
            supply: mv(5_000),
        };
        let pins = Accelerator {
            signal1: mv(300),
            signal2: mv(2_700),
            supply: mv(2_500),
        };
        assert_eq!(sensor.at_pins(), pins);
        assert_eq!(pins.at_sensor(), sensor);
    }

    #[test]
    fn the_window_is_a_share_of_the_supply() {
        // 5 % and 95 % of 5000 mV at the sensor are 150 mV and 2850 mV at
        // the pin.
        let at = |signal1: u32| Accelerator {
            signal1: mv(signal1),
            signal2: mv(3_000 - signal1),
            supply: mv(2_500),
        };
        assert!(at(149).signal_implausible());
        assert!(!at(150).signal_implausible());
        assert!(!at(2_850).signal_implausible());
        assert!(at(2_851).signal_implausible());
    }

    /// 20 % of the supply at the sensor. With 5000 mV that is 1000 mV, which is
    /// 600 mV at the pin.
    #[test]
    fn the_released_limit_is_a_share_of_the_supply() {
        let is_below = |signal1: u32, supply: u32| {
            Accelerator {
                signal1: mv(signal1),
                supply: mv(supply),
                ..Accelerator::default()
            }
            .is_below_released_limit()
        };
        assert!(is_below(300, 2_500));
        assert!(is_below(599, 2_500));
        assert!(!is_below(600, 2_500));
        assert!(!is_below(2_700, 2_500));
        // The supply at its limits, 4500 mV and 5500 mV at the sensor.
        assert!(is_below(539, 2_250));
        assert!(!is_below(540, 2_250));
        assert!(is_below(659, 2_750));
        assert!(!is_below(660, 2_750));
    }

    #[test]
    fn the_supply_is_4_5_to_5_5_v() {
        let at = |supply: u32| Accelerator {
            supply: mv(supply),
            ..Accelerator::default()
        };
        // At the pin, half the voltage at the sensor.
        assert!(at(2_249).supply_out_of_range());
        assert!(!at(2_250).supply_out_of_range());
        assert!(!at(2_750).supply_out_of_range());
        assert!(at(2_751).supply_out_of_range());
    }

    #[test]
    fn scaling_rounds_to_the_nearest_millivolt() {
        assert_eq!(SIGNAL_DIVIDER.at_input(mv(1)), mv(2));
        assert_eq!(SIGNAL_DIVIDER.at_pin(mv(1)), mv(1));
        assert_eq!(SIGNAL_DIVIDER.at_pin(mv(2)), mv(1));
    }

    #[test]
    fn scaling_saturates() {
        assert_eq!(SIGNAL_DIVIDER.at_input(mv(u32::MAX)), mv(u32::MAX));
        assert_eq!(Divider::new(0, 0).at_input(mv(1)), mv(u32::MAX));
    }
}
