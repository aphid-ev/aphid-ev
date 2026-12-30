//! From raw ADC readings to volts, for the 12-bit ADC of the STM32G4.
//!
//! The ADC measures relative to its reference pin, VREF+, which is a supply
//! of the board and not exactly 3.3 V. The MCU has an internal reference,
//! VREFINT, that does not follow the supply. A reading of it therefore tells
//! what VREF+ is.

use crate::units::Millivolts;

/// The reference of the ADC, as measured through VREFINT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AdcReference {
    calibration: u16,
    /// Never zero.
    reading: u16,
}

impl AdcReference {
    /// The highest reading, for a pin at VREF+.
    const FULL_SCALE: u16 = 4095;
    /// VREF+ when ST took the calibration reading.
    const CALIBRATED_AT: Millivolts = Millivolts::new(3000);

    /// `calibration` is `VREFINT_CAL`, the factory reading of VREFINT that is
    /// stored in the MCU, and `reading` a reading of VREFINT now.
    ///
    /// A reading of zero means that the ADC or VREFINT has failed. It counts
    /// as one, so every pin that is not at 0 V then reads far too high.
    pub const fn from_vrefint(calibration: u16, reading: u16) -> Self {
        Self {
            calibration,
            reading: if reading == 0 { 1 } else { reading },
        }
    }

    /// The voltage at VREF+.
    pub const fn voltage(self) -> Millivolts {
        self.pin_voltage(Self::FULL_SCALE)
    }

    /// The voltage at a pin with the reading `raw`, to the nearest millivolt.
    pub const fn pin_voltage(self, raw: u16) -> Millivolts {
        // One division for both steps, VREF+ and the pin, so that only the
        // result is rounded. The product needs 44 bits, and the result of
        // the highest arguments still fits in 32.
        let numerator = Self::CALIBRATED_AT.get() as u64 * self.calibration as u64 * raw as u64;
        let denominator = self.reading as u64 * Self::FULL_SCALE as u64;
        Millivolts::new(((numerator + denominator / 2) / denominator) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1.21 V at the 3.0 V of the calibration, a typical value.
    const CALIBRATION: u16 = 1650;

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    /// What the ADC reads for a voltage, with VREF+ at `reference`.
    fn read(voltage: f64, reference: f64) -> u16 {
        (voltage / reference * 4095.0).round() as u16
    }

    #[test]
    fn the_reference_follows_from_the_vrefint_reading() {
        for (reading, reference) in [(1650, 3000), (1500, 3300), (1456, 3400)] {
            let adc = AdcReference::from_vrefint(CALIBRATION, reading);
            assert_eq!(adc.voltage(), mv(reference));
        }
    }

    #[test]
    fn a_pin_is_scaled_from_zero_to_the_reference() {
        let adc = AdcReference::from_vrefint(CALIBRATION, 1500);

        assert_eq!(adc.pin_voltage(0), mv(0));
        assert_eq!(adc.pin_voltage(1365), mv(1100));
        assert_eq!(adc.pin_voltage(4095), mv(3300));
    }

    #[test]
    fn rounds_to_the_nearest_millivolt() {
        // 3000 mV / 4095 is 0.733 mV for each step.
        let adc = AdcReference::from_vrefint(CALIBRATION, CALIBRATION);

        assert_eq!(adc.pin_voltage(1), mv(1)); // 0.73
        assert_eq!(adc.pin_voltage(2), mv(1)); // 1.47
        assert_eq!(adc.pin_voltage(3), mv(2)); // 2.20
        assert_eq!(adc.pin_voltage(5), mv(4)); // 3.66
    }

    /// The accelerator supply, 2.5 V at the pin, reads the same whatever
    /// VREF+ is. With a fixed 3.3 V it would read 2.75 V at 3.0 V.
    #[test]
    fn a_change_of_the_reference_does_not_change_the_result() {
        let vrefint = f64::from(CALIBRATION) / 4095.0 * 3.0;
        for step in 0..=60 {
            let reference = 3.0 + f64::from(step) / 100.0;
            let adc = AdcReference::from_vrefint(CALIBRATION, read(vrefint, reference));
            let pin = adc.pin_voltage(read(2.5, reference));
            assert!(pin.abs_diff(mv(2500)) <= mv(2), "{pin:?} at {reference} V");
        }
    }

    #[test]
    fn a_failed_vrefint_reads_far_too_high() {
        let adc = AdcReference::from_vrefint(CALIBRATION, 0);

        assert_eq!(adc.pin_voltage(0), mv(0));
        assert!(adc.pin_voltage(1) > mv(1000));
        assert!(adc.pin_voltage(4095) > mv(4_000_000));
    }

    #[test]
    fn a_missing_calibration_reads_zero() {
        let adc = AdcReference::from_vrefint(0, 1500);

        assert_eq!(adc.pin_voltage(4095), mv(0));
    }

    #[test]
    fn no_value_panics_or_wraps() {
        let mut highest = mv(0);
        for calibration in [0, 1, CALIBRATION, u16::MAX] {
            for reading in [0, 1, 1500, u16::MAX] {
                let adc = AdcReference::from_vrefint(calibration, reading);
                for raw in [0, 1, 4095, u16::MAX] {
                    highest = highest.max(adc.pin_voltage(raw));
                }
            }
        }
        // 3000 * 65535 * 65535 / 4095, below the limit of the type.
        assert_eq!(highest, mv(3_146_400_165));
    }
}
