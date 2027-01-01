//! From the readings of the ADCs to the current and the voltages of the pack.
//!
//! Safety-relevant: a reading that is wrong has to become an unknown value.
//! An amplifier without its isolated supply gives 0 V, which would pass for an
//! open contactor. The `bms` wiki page has the circuit and the checks under
//! "Current and voltage measurement".

use ecu_core::{AdcReference, Microvolts, Milliamperes, Millivolts};

use crate::current::RawCurrent;
use crate::inputs::{MAX_CURRENTS, PackVoltages};

/// What the internal reference of the MCU gives the ADCs.
pub const REFERENCE: Millivolts = Millivolts::new(2_900);
/// How far the reference may be from [`REFERENCE`], measured with VREFINT. It
/// needs 3.135 V on the 3.3 V rail, and can follow the rail down below that.
/// The reference has an error of 0.14 % and the measurement of it about 1 %, or
/// 33 mV together. A proposal.
pub const REFERENCE_TOLERANCE: Millivolts = Millivolts::new(50);

/// The mean of the two outputs of an amplifier that works, 1.44 V. Outside
/// this the amplifier has no 3.3 V or a connection to the ADC is broken.
pub const COMMON_MODE: core::ops::RangeInclusive<Millivolts> =
    Millivolts::new(1_300)..=Millivolts::new(1_600);

/// A pack voltage above this, of either sign, comes from an input that is open
/// at its 20 kΩ resistor. The pack has at most 204 V.
pub const MAX_VOLTAGE: Millivolts = Millivolts::new(280_000);

/// Safe power is present from this voltage. A main contactor can release at
/// 7 V (Littelfuse DCNHE250), and has to count as open then. A proposal.
pub const SAFE_POWER_PRESENT: Millivolts = Millivolts::new(8_000);

/// The gain of the AMC3302 from the shunt to its output.
const CURRENT_GAIN: i64 = 41;
/// The gain of the AMC3330 from the divider to its output.
const VOLTAGE_GAIN: i64 = 2;
/// The divider of a pack voltage: 5 MΩ and the two 100 kΩ of the negative lead
/// over 20 kΩ.
const VOLTAGE_RATIO: i64 = 261;
/// The divider of safe power, 100 kΩ over 10 kΩ.
const SAFE_POWER_RATIO: u32 = 11;

/// The readings of the two outputs of an isolated amplifier, each against
/// ground and from the same ADC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AmplifierReading {
    pub positive: u16,
    pub negative: u16,
}

impl AmplifierReading {
    /// The scale of the readings. The reference is more exact than VREFINT, which
    /// therefore only checks it.
    const SCALE: AdcReference = AdcReference::from_voltage(REFERENCE);

    /// The voltage between the two outputs, or `None` if the amplifier cannot
    /// work.
    fn output(self) -> Option<Microvolts> {
        let sum = Self::SCALE.pin_voltage(self.positive) + Self::SCALE.pin_voltage(self.negative);
        COMMON_MODE
            .contains(&Millivolts::new(sum.get() / 2))
            .then(|| Self::SCALE.voltage_between(self.positive, self.negative))
    }
}

/// Everything that the ADCs read for one step, and the DIAG line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Readings {
    /// The reference of the ADCs as VREFINT measures it.
    pub reference: AdcReference,
    /// The common DIAG line of the amplifiers is high, so each has its
    /// isolated supply.
    pub diag: bool,
    /// The shunt in each millisecond since the last step, oldest first.
    pub currents: [Option<AmplifierReading>; MAX_CURRENTS],
    pub stack: AmplifierReading,
    pub output: AmplifierReading,
    pub safe_power: u16,
}

impl Readings {
    /// The output of an amplifier, or `None` when the reading cannot be
    /// trusted.
    fn amplifier(&self, reading: AmplifierReading) -> Option<Microvolts> {
        let referenced = self.reference.voltage().abs_diff(REFERENCE) <= REFERENCE_TOLERANCE;
        reading.output().filter(|_| self.diag && referenced)
    }

    /// The string current of each millisecond, for
    /// [`Inputs::currents`](crate::Inputs::currents).
    pub fn currents(&self) -> [Option<RawCurrent>; MAX_CURRENTS] {
        self.currents.map(|reading| {
            let output = i64::from(self.amplifier(reading?)?.get());
            // The shunt has 100 µΩ, so 1 µV is 10 mA.
            let current = i32::try_from(output * 10 / CURRENT_GAIN).ok()?;
            Some(RawCurrent::new(Milliamperes::new(current)))
        })
    }

    /// The two voltages of the pack. A negative one is given as 0 V: the
    /// terminals are reversed while the other pack is connected alone.
    pub fn voltages(&self) -> PackVoltages {
        let voltage = |reading| {
            let output = i64::from(self.amplifier(reading)?.get());
            let millivolts = output * VOLTAGE_RATIO / (VOLTAGE_GAIN * 1_000);
            let size = Millivolts::new(u32::try_from(millivolts.unsigned_abs()).ok()?);
            (size <= MAX_VOLTAGE).then_some(if millivolts < 0 {
                Millivolts::ZERO
            } else {
                size
            })
        };
        PackVoltages {
            stack: voltage(self.stack),
            output: voltage(self.output),
        }
    }

    /// Whether the coils of the contactors have their supply.
    pub fn has_safe_power(&self) -> bool {
        let pin = self.reference.pin_voltage(self.safe_power).get();
        Millivolts::new(pin.saturating_mul(SAFE_POWER_RATIO)) >= SAFE_POWER_PRESENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::current::CurrentCorrection;
    use ecu_core::Fraction;

    /// 1.21 V at the 3.0 V of the calibration.
    const CALIBRATION: u16 = 1_652;

    /// The ADC with its reference at `volts`.
    #[derive(Clone, Copy)]
    struct Adc {
        volts: f64,
    }

    impl Adc {
        const GOOD: Self = Self { volts: 2.9 };

        fn read(self, volts: f64) -> u16 {
            (volts / self.volts * 4_095.0).round().clamp(0.0, 4_095.0) as u16
        }

        fn reference(self) -> AdcReference {
            let vrefint = f64::from(CALIBRATION) / 4_095.0 * 3.0;
            AdcReference::from_vrefint(CALIBRATION, self.read(vrefint))
        }

        /// An amplifier with `difference` volts between its outputs.
        fn amplifier(self, difference: f64) -> AmplifierReading {
            AmplifierReading {
                positive: self.read(1.44 + difference / 2.0),
                negative: self.read(1.44 - difference / 2.0),
            }
        }

        fn current(self, amperes: f64) -> AmplifierReading {
            self.amplifier(amperes * 100.0e-6 * 41.0)
        }

        fn pack(self, volts: f64) -> AmplifierReading {
            self.amplifier(volts / 261.0 * 2.0)
        }

        /// A connected pack with 200 V and 100 A, and 12 V of safe power.
        fn readings(self) -> Readings {
            let mut readings = Readings {
                reference: self.reference(),
                diag: true,
                currents: [None; MAX_CURRENTS],
                stack: self.pack(200.0),
                output: self.pack(199.0),
                safe_power: self.read(12.0 / 11.0),
            };
            readings.currents[..10].fill(Some(self.current(100.0)));
            readings
        }
    }

    const UNKNOWN: PackVoltages = PackVoltages {
        stack: None,
        output: None,
    };

    fn current(reading: AmplifierReading) -> Option<i32> {
        let mut readings = Adc::GOOD.readings();
        readings.currents[0] = Some(reading);
        let [first, ..] = readings.currents();
        first.map(|raw| CurrentCorrection::new().correct(raw, Fraction::ONE).get())
    }

    fn stack(reading: AmplifierReading) -> Option<u32> {
        let readings = Readings {
            stack: reading,
            ..Adc::GOOD.readings()
        };
        readings.voltages().stack.map(Millivolts::get)
    }

    /// Within one step of the ADC, which is 173 mA.
    #[test]
    fn a_current_has_its_size_and_its_sign() {
        for amperes in [0, 1, 100, 350, 500, -30, -100] {
            let read = current(Adc::GOOD.current(f64::from(amperes))).unwrap();
            let error = read - amperes * 1_000;
            assert!(error.abs() <= 200, "{amperes} A: {read} mA");
        }
    }

    /// The amplifier clips at 640 A, which has to stay above the trip.
    #[test]
    fn a_current_at_the_limit_of_the_amplifier_is_known() {
        assert!(current(Adc::GOOD.current(640.0)).unwrap() > 630_000);
        assert!(current(Adc::GOOD.current(-640.0)).unwrap() < -630_000);
    }

    #[test]
    fn each_millisecond_keeps_its_place() {
        let mut readings = Adc::GOOD.readings();
        readings.currents[3] = None;
        let currents = readings.currents().map(|current| current.is_some());
        for (index, known) in currents.into_iter().enumerate() {
            assert_eq!(known, index < 10 && index != 3, "{index}");
        }
    }

    #[test]
    fn a_voltage_is_scaled_by_the_divider() {
        for volts in [0, 20, 177, 204, 261] {
            let read = stack(Adc::GOOD.pack(f64::from(volts))).unwrap();
            let error = read.abs_diff(volts * 1_000);
            assert!(error <= 100, "{volts} V: {read} mV");
        }
    }

    /// The pack is reversed just before every precharge.
    #[test]
    fn a_reversed_voltage_reads_0_v() {
        assert_eq!(stack(Adc::GOOD.pack(-200.0)), Some(0));
    }

    #[test]
    fn an_open_input_of_either_sign_is_unknown() {
        assert!(stack(Adc::GOOD.pack(279.0)).is_some());
        assert_eq!(stack(Adc::GOOD.pack(281.0)), None);
        assert_eq!(stack(Adc::GOOD.pack(-281.0)), None);
    }

    #[test]
    fn a_dead_isolated_supply_makes_every_amplifier_unknown() {
        let readings = Readings {
            diag: false,
            ..Adc::GOOD.readings()
        };
        assert_eq!(readings.voltages(), UNKNOWN);
        assert!(readings.currents().iter().all(Option::is_none));
        // Its divider is on the 12 V side.
        assert!(readings.has_safe_power());
    }

    /// Without its 3.3 V, or with one or both connections broken. A broken one
    /// reads 0 V through its resistor to ground.
    #[test]
    fn an_amplifier_without_its_common_mode_is_unknown() {
        let good = Adc::GOOD.pack(0.0);
        for reading in [
            AmplifierReading::default(),
            AmplifierReading {
                positive: 0,
                ..good
            },
            AmplifierReading {
                negative: 0,
                ..good
            },
            AmplifierReading {
                positive: 4_095,
                negative: 4_095,
            },
        ] {
            assert_eq!(stack(reading), None, "{reading:?}");
            assert_eq!(current(reading), None, "{reading:?}");
        }
    }

    /// One dead channel says nothing about the others.
    #[test]
    fn the_two_voltages_are_independent() {
        let readings = Readings {
            output: AmplifierReading::default(),
            ..Adc::GOOD.readings()
        };
        let PackVoltages { stack, output } = readings.voltages();
        assert!(stack.is_some());
        assert_eq!(output, None);
    }

    /// With less than 3.135 V on the 3.3 V rail the reference falls.
    #[test]
    fn a_wrong_reference_makes_every_amplifier_unknown() {
        for (volts, known) in [(2.8, false), (2.88, true), (2.92, true), (3.3, false)] {
            let readings = Adc { volts }.readings();
            assert_eq!(readings.voltages() != UNKNOWN, known, "{volts} V");
            assert_eq!(readings.currents()[0].is_some(), known, "{volts} V");
        }
    }

    #[test]
    fn safe_power_is_present_from_8_v() {
        for (volts, present) in [(0.0, false), (7.9, false), (8.1, true), (16.0, true)] {
            let readings = Readings {
                safe_power: Adc::GOOD.read(volts / 11.0),
                ..Adc::GOOD.readings()
            };
            assert_eq!(readings.has_safe_power(), present, "{volts} V");
        }
    }

    #[test]
    fn nothing_is_known_without_readings() {
        let readings = Readings::default();
        assert_eq!(readings.voltages(), UNKNOWN);
        assert_eq!(readings.currents(), [None; MAX_CURRENTS]);
        assert!(!readings.has_safe_power());
    }
}
