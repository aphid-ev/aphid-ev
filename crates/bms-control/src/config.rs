//! The parameters of a BMS controller.
//!
//! Every parameter has a [`Bounds`] with its default, and [`Config::check`]
//! is the one place they are checked. A `Config` reaches the step function
//! only after that check.

use ecu_core::{Bounds, Fraction, OutOfBounds};

use crate::balancing::BalancingConfig;
use crate::limits::LimitConfig;
use crate::protection::ProtectionConfig;
use crate::state_of_charge::ChargeConfig;

/// The gain of the string current. The shunt has a tolerance of 5 %, so a
/// gain outside these bounds comes from another fault.
pub const CURRENT_GAIN: Bounds<Fraction> = Bounds {
    name: "current gain",
    min: Fraction::from_percent(90),
    max: Fraction::from_percent(110),
    default: Fraction::ONE,
};

/// The parameters of a BMS controller. Both packs have the same ones, with
/// their own values.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Config {
    /// What the current from the shunt is multiplied by, see
    /// [`CurrentCorrection`](crate::current::CurrentCorrection). Each shunt
    /// has its own.
    pub current_gain: Fraction,
    /// The main contactors have auxiliary contacts, and the BMS checks them.
    pub auxiliary_contacts: bool,
    pub limits: LimitConfig,
    pub protection: ProtectionConfig,
    pub charge: ChargeConfig,
    pub balancing: BalancingConfig,
}

impl Config {
    /// Checks every parameter against its bounds, and the rules between
    /// parameters.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        CURRENT_GAIN.check(self.current_gain)?;
        self.charge.check()?;
        self.balancing.check()?;
        self.protection.check()?;
        self.limits.check(&self.protection)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            current_gain: CURRENT_GAIN.default,
            auxiliary_contacts: true,
            limits: LimitConfig::default(),
            protection: ProtectionConfig::default(),
            charge: ChargeConfig::default(),
            balancing: BalancingConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::celsius;
    use ecu_core::Millivolts;

    #[test]
    fn the_default_config_passes_its_check() {
        assert_eq!(Config::default().check(), Ok(()));
        assert_eq!(Config::default().current_gain, Fraction::ONE);
        assert!(Config::default().auxiliary_contacts);
    }

    #[test]
    fn a_gain_outside_90_to_110_percent_is_refused() {
        for (hundredths, accepted) in [
            (0, false),
            (8_999, false),
            (9_000, true),
            (11_000, true),
            (11_001, false),
        ] {
            let config = Config {
                current_gain: Fraction::from_hundredths_of_percent(hundredths),
                ..Config::default()
            };
            assert_eq!(config.check().is_ok(), accepted, "{hundredths}");
        }
    }

    /// Otherwise the contactors would open before the current is limited.
    #[test]
    fn the_current_limits_stay_inside_the_open_requests() {
        type Change = fn(&mut ProtectionConfig);
        let refused: [Change; 6] = [
            |protection| protection.open_voltage_high = Millivolts::new(4_129),
            |protection| protection.open_voltage_low = Millivolts::new(3_101),
            |protection| protection.discharge_temperatures.low = celsius(-17),
            |protection| protection.discharge_temperatures.high = celsius(52),
            |protection| protection.charge_temperatures.low = celsius(3),
            |protection| protection.charge_temperatures.high = celsius(42),
        ];
        for (index, change) in refused.into_iter().enumerate() {
            let mut config = Config::default();
            change(&mut config.protection);
            assert_eq!(config.protection.check(), Ok(()), "{index}");
            assert!(config.check().is_err(), "{index}");
        }
    }
}
