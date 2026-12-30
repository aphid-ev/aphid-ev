//! The 12 V supplies that the MCUs measure: the board's dividers, from the
//! `vcm-electrical` wiki page.

use crate::accelerator::Divider;

/// The divider of the protected B+ supply, at the main MCU: 1 MΩ over
/// 100 kΩ.
pub const B_PLUS_DIVIDER: Divider = Divider::new(1_000_000, 100_000);
/// The divider of the SAFE PWR pin, one at each MCU: 100 kΩ over 10 kΩ.
pub const SAFE_POWER_DIVIDER: Divider = Divider::new(100_000, 10_000);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accelerator::ADC_FULL_SCALE;
    use ecu_core::Millivolts;

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    /// The wiki gives 1.09 V for 12 V, and 2.95 V for the 32.4 V of the TVS
    /// diode, which is still within the range of the ADC.
    #[test]
    fn the_pin_voltages_are_those_on_the_wiki() {
        for divider in [B_PLUS_DIVIDER, SAFE_POWER_DIVIDER] {
            assert_eq!(divider.at_pin(mv(12_000)), mv(1_091));
            assert_eq!(divider.at_pin(mv(32_400)), mv(2_945));
            assert!(divider.at_pin(mv(32_400)) < ADC_FULL_SCALE);
        }
    }

    #[test]
    fn a_reading_scales_back_to_the_supply() {
        for divider in [B_PLUS_DIVIDER, SAFE_POWER_DIVIDER] {
            assert_eq!(divider.at_input(mv(0)), mv(0));
            assert_eq!(divider.at_input(mv(1_091)), mv(12_001));
            assert_eq!(divider.at_input(mv(1_300)), mv(14_300));
        }
    }
}
