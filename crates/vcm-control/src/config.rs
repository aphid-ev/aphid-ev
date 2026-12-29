//! The parameters of the main application.
//!
//! Every parameter has a [`Bounds`](ecu_core::Bounds) with its default, and
//! [`Config::check`] is the one place they are checked. A `Config` reaches the
//! step function only after that check; the parameter store calls it on load
//! and on every write.

use ecu_core::{Duration, OutOfBounds};

use crate::driver::{BRAKE_DISAGREEMENT_TIME, PedalCalibration};

/// The parameters of the main application.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Config {
    pub pedal: PedalCalibration,
    /// See [`BRAKE_DISAGREEMENT_TIME`].
    pub brake_disagreement_time: Duration,
}

impl Config {
    /// Checks every parameter against its bounds, and the rules between
    /// parameters.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        self.pedal.check()?;
        BRAKE_DISAGREEMENT_TIME.check(self.brake_disagreement_time)?;
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pedal: PedalCalibration::default(),
            brake_disagreement_time: BRAKE_DISAGREEMENT_TIME.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Fraction;

    #[test]
    fn the_default_config_passes_its_check() {
        assert_eq!(Config::default().check(), Ok(()));
    }

    #[test]
    fn a_refused_pedal_calibration_refuses_the_config() {
        let mut config = Config::default();
        config.pedal.rest = Fraction::from_percent(21);

        assert!(config.check().is_err());
    }

    #[test]
    fn the_brake_disagreement_time_is_0_2_to_5_s() {
        for (millis, accepted) in [(199, false), (200, true), (5_000, true), (5_001, false)] {
            let config = Config {
                brake_disagreement_time: Duration::from_millis(millis),
                ..Config::default()
            };
            assert_eq!(config.check().is_ok(), accepted, "{millis}");
        }
    }
}
