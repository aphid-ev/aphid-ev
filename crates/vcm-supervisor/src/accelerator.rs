//! The monitor's check of the accelerator, from the `monitor-firmware` wiki
//! page under "Faulty accelerator signal" and "Faulty accelerator supply".
//!
//! The check needs no calibration. It uses only the sensor's ratiometric
//! outputs and the board's dividers, through the fixed limits in
//! `vcm_common::accelerator`. Each check takes the readings at the ADC
//! pins and compares them at the sensor.

use ecu_core::{Debounce, Duration, Fraction, Instant, Millivolts};
use vcm_common::accelerator::{
    RELEASED, SIGNAL_MAX, SIGNAL_MIN, SUM_TOLERANCE, SUPPLY_NOMINAL, SUPPLY_TOLERANCE,
};
use vcm_common::link::Accelerator;

/// How long a fault condition has to hold before it is a fault.
pub const FAULT_DELAY: Duration = Duration::from_millis(100);

/// The accelerator faults found at one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcceleratorFaults {
    /// "Faulty accelerator signal" on the wiki page.
    pub signal: bool,
    /// "Faulty accelerator supply" on the wiki page.
    pub supply: bool,
}

/// Confirms each accelerator fault once its condition has held for
/// [`FAULT_DELAY`]. A fault clears as soon as its condition goes; the
/// monitor's state machine latches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceleratorCheck {
    signal: Debounce,
    supply: Debounce,
}

impl AcceleratorCheck {
    pub const fn new() -> Self {
        Self {
            signal: Debounce::new(false, FAULT_DELAY, Duration::ZERO),
            supply: Debounce::new(false, FAULT_DELAY, Duration::ZERO),
        }
    }

    /// Checks the readings at the ADC pins, taken at `now`.
    pub fn update(&mut self, now: Instant, pins: &Accelerator) -> AcceleratorFaults {
        AcceleratorFaults {
            signal: self.signal.update(now, Self::signal_implausible(pins)),
            supply: self.supply.update(now, Self::supply_out_of_range(pins)),
        }
    }

    /// Whether a signal is outside its window, or the two signals do not add up
    /// to the supply. Without a supply the signals have no meaning, so a supply
    /// of 0 V makes them implausible.
    pub fn signal_implausible(pins: &Accelerator) -> bool {
        let readings = pins.at_sensor();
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

    /// Whether the supply is outside its tolerance.
    pub fn supply_out_of_range(pins: &Accelerator) -> bool {
        let supply = pins.at_sensor().supply;
        supply.abs_diff(SUPPLY_NOMINAL) > SUPPLY_NOMINAL * SUPPLY_TOLERANCE
    }

    /// Whether the pedal is released: ACCEL 1 below its share of the supply.
    pub fn is_released(pins: &Accelerator) -> bool {
        let readings = pins.at_sensor();
        readings.signal1 < readings.supply * RELEASED
    }
}

impl Default for AcceleratorCheck {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vcm_common::accelerator::ADC_FULL_SCALE;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    /// The readings at the pins for voltages at the sensor.
    fn sensor(signal1: u32, signal2: u32, supply: u32) -> Accelerator {
        Accelerator {
            signal1: mv(signal1),
            signal2: mv(signal2),
            supply: mv(supply),
        }
        .at_pins()
    }

    /// A healthy pedal at `position` per mille of its travel: ACCEL 1 rises
    /// from 10 % to 90 % of the supply and ACCEL 2 falls from 90 % to 10 %.
    fn pedal(position: u32, supply: u32) -> Accelerator {
        let signal1 = supply * (100 + position * 8 / 10) / 1000;
        sensor(signal1, supply - signal1, supply)
    }

    /// Feeds the same readings every 10 ms from `from` to `to` inclusive and
    /// returns the faults of the last step.
    fn hold(
        check: &mut AcceleratorCheck,
        from: u32,
        to: u32,
        readings: &Accelerator,
    ) -> AcceleratorFaults {
        let mut faults = AcceleratorFaults::default();
        for now in (from..=to).step_by(10) {
            faults = check.update(ms(now), readings);
        }
        faults
    }

    const NONE: AcceleratorFaults = AcceleratorFaults {
        signal: false,
        supply: false,
    };
    const SIGNAL: AcceleratorFaults = AcceleratorFaults {
        signal: true,
        supply: false,
    };

    #[test]
    fn a_healthy_pedal_across_its_travel_and_the_supply_range() {
        for supply in [4_500, 5_000, 5_500] {
            let mut check = AcceleratorCheck::new();
            for (step, position) in (0..=1000).step_by(10).enumerate() {
                let now = ms(u32::try_from(step).unwrap() * 10);
                let readings = pedal(position, supply);
                assert_eq!(
                    check.update(now, &readings),
                    NONE,
                    "{position} ‰ at {supply} mV"
                );
                assert!(!AcceleratorCheck::signal_implausible(&readings));
            }
        }
    }

    #[test]
    fn the_released_window() {
        assert!(AcceleratorCheck::is_released(&pedal(0, 5_000)));
        assert!(AcceleratorCheck::is_released(&pedal(120, 5_000)));
        assert!(!AcceleratorCheck::is_released(&pedal(130, 5_000)));
        assert!(!AcceleratorCheck::is_released(&pedal(1000, 5_000)));
    }

    /// Each open wire reads 0 V through the divider's pull-down.
    #[test]
    fn each_open_signal_wire_is_found() {
        for readings in [sensor(0, 4_500, 5_000), sensor(500, 0, 5_000)] {
            let mut check = AcceleratorCheck::new();
            assert_eq!(hold(&mut check, 0, 90, &readings), NONE);
            assert_eq!(hold(&mut check, 100, 100, &readings), SIGNAL);
        }
    }

    #[test]
    fn an_open_supply_wire_is_found() {
        // Without its supply the sensor's outputs fall to 0 V as well.
        let readings = sensor(0, 0, 0);
        let mut check = AcceleratorCheck::new();
        assert_eq!(hold(&mut check, 0, 90, &readings), NONE);
        assert_eq!(
            hold(&mut check, 100, 100, &readings),
            AcceleratorFaults {
                signal: true,
                supply: true,
            }
        );
    }

    #[test]
    fn the_window_is_a_share_of_the_supply() {
        // 5 % and 95 % of 5000 mV at the sensor are 150 mV and 2850 mV at
        // the pin.
        let at = |signal1: u32| Accelerator {
            signal1: mv(signal1),
            signal2: mv(3_000 - signal1),
            supply: mv(3_000),
        };
        assert!(AcceleratorCheck::signal_implausible(&at(149)));
        assert!(!AcceleratorCheck::signal_implausible(&at(150)));
        assert!(!AcceleratorCheck::signal_implausible(&at(2_850)));
        assert!(AcceleratorCheck::signal_implausible(&at(2_851)));
    }

    #[test]
    fn each_signal_wire_shorted_to_the_supply_is_found() {
        for readings in [sensor(5_000, 4_500, 5_000), sensor(500, 5_000, 5_000)] {
            let mut check = AcceleratorCheck::new();
            assert_eq!(hold(&mut check, 0, 100, &readings), SIGNAL);
        }
    }

    /// When one output drives the shorted pair, both read its level and the
    /// sum is twice that level.
    #[test]
    fn two_signals_shorted_together_are_found_away_from_half_travel() {
        for level in [500, 1_500, 3_500, 4_500] {
            let readings = sensor(level, level, 5_000);
            let mut check = AcceleratorCheck::new();
            assert_eq!(hold(&mut check, 0, 100, &readings), SIGNAL, "{level} mV");
        }
    }

    /// When both outputs drive the shorted pair equally, it settles at half
    /// the supply, and the sum is the supply. No check on this page can
    /// tell that from a pedal at half travel.
    #[test]
    fn two_signals_shorted_together_at_half_the_supply_are_not_found() {
        let readings = sensor(2_500, 2_500, 5_000);
        let mut check = AcceleratorCheck::new();
        assert_eq!(hold(&mut check, 0, 1_000, &readings), NONE);
    }

    #[test]
    fn a_supply_outside_its_tolerance_is_found() {
        for supply in [4_400, 5_600] {
            let readings = pedal(0, supply);
            let mut check = AcceleratorCheck::new();
            assert_eq!(
                hold(&mut check, 0, 100, &readings),
                AcceleratorFaults {
                    signal: false,
                    supply: true,
                },
                "{supply} mV"
            );
        }
    }

    /// ACCEL 5V shorted to the battery puts the pin on its clamp, and the
    /// ADC reads full scale. With a supply divider of 0.6, full scale is
    /// 5.5 V at the sensor, the upper limit itself, so the short is not
    /// found. A divider with headroom above 5.5 V finds it.
    #[test]
    fn a_supply_shorted_to_the_battery_reads_as_5_5_v() {
        let pins = Accelerator {
            supply: ADC_FULL_SCALE,
            ..pedal(0, 5_500)
        };
        assert!(!AcceleratorCheck::supply_out_of_range(&pins));
    }

    #[test]
    fn a_fault_shorter_than_the_delay_is_not_a_fault() {
        let mut check = AcceleratorCheck::new();
        let open = sensor(0, 4_500, 5_000);
        assert_eq!(hold(&mut check, 0, 90, &open), NONE);
        assert_eq!(hold(&mut check, 100, 200, &pedal(0, 5_000)), NONE);
        assert_eq!(hold(&mut check, 210, 300, &open), NONE);
    }

    #[test]
    fn a_fault_clears_when_its_condition_goes() {
        let mut check = AcceleratorCheck::new();
        assert_eq!(hold(&mut check, 0, 100, &sensor(0, 4_500, 5_000)), SIGNAL);
        assert_eq!(hold(&mut check, 110, 110, &pedal(0, 5_000)), NONE);
    }
}
