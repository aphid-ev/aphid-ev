//! The parameters of the main application.
//!
//! Every parameter has a [`Bounds`](ecu_core::Bounds) with its default, and
//! [`Config::check`] is the one place they are checked. A `Config` reaches the
//! step function only after that check: [`Settings`](crate::Settings) makes it
//! on load and on every write.

use ecu_core::{Duration, OutOfBounds, Speed};

use crate::direction::{HIGHEST_STANDSTILL_RPM, STANDSTILL_SPEED};
use crate::driver::{BRAKE_DISAGREEMENT_TIME, PedalCalibration};
use crate::speed::Drivetrain;
use crate::stop_lamps::StopLampParameters;
use crate::torque::TorqueParameters;

/// The parameters of the main application.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Config {
    pub pedal: PedalCalibration,
    /// See [`BRAKE_DISAGREEMENT_TIME`].
    pub brake_disagreement_time: Duration,
    pub drivetrain: Drivetrain,
    /// See [`STANDSTILL_SPEED`].
    pub standstill_speed: Speed,
    pub torque: TorqueParameters,
    pub stop_lamps: StopLampParameters,
}

impl Config {
    /// Checks every parameter against its bounds, and the rules between
    /// parameters.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        self.pedal.check()?;
        BRAKE_DISAGREEMENT_TIME.check(self.brake_disagreement_time)?;
        self.drivetrain.check()?;
        STANDSTILL_SPEED.check(self.standstill_speed)?;
        if self.drivetrain.speed(HIGHEST_STANDSTILL_RPM) < self.standstill_speed {
            return Err(OutOfBounds {
                parameter: STANDSTILL_SPEED.name,
            });
        }
        self.torque.check(&self.pedal, &self.drivetrain)?;
        self.stop_lamps.check()?;
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pedal: PedalCalibration::default(),
            brake_disagreement_time: BRAKE_DISAGREEMENT_TIME.default,
            drivetrain: Drivetrain::default(),
            standstill_speed: STANDSTILL_SPEED.default,
            torque: TorqueParameters::default(),
            stop_lamps: StopLampParameters::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::{Fraction, Millimetres, Ratio};
    use proptest::prelude::*;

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
    fn a_refused_drivetrain_refuses_the_config() {
        let mut config = Config::default();
        config.drivetrain.gear = Ratio::from_thousandths(0);

        assert!(config.check().is_err());
    }

    #[test]
    fn the_standstill_speed_is_1_to_5_km_h() {
        for (deci_kmh, accepted) in [(9, false), (10, true), (50, true), (51, false)] {
            let config = Config {
                standstill_speed: Speed::from_deci_kmh(deci_kmh),
                ..Config::default()
            };
            assert_eq!(config.check().is_ok(), accepted, "{deci_kmh}");
        }
    }

    /// The motor turns faster for the same speed in a lower gear, so there
    /// the 400 rpm are reached before the upper bound.
    #[test]
    fn the_standstill_speed_stays_below_400_rpm() {
        for (gear, deci_kmh, accepted) in [
            (2_060, 50, true),
            (3_780, 29, true),
            (3_780, 30, false),
            (4_000, 50, false),
        ] {
            let mut config = Config {
                standstill_speed: Speed::from_deci_kmh(deci_kmh),
                ..Config::default()
            };
            config.drivetrain.gear = Ratio::from_thousandths(gear);
            assert_eq!(config.check().is_ok(), accepted, "{gear} {deci_kmh}");
        }
    }

    proptest! {
        /// With any accepted parameters, a motor at 400 rpm or above is not a
        /// stopped car.
        #[test]
        fn no_accepted_config_takes_400_rpm_as_stopped(
            gear in 500..=4_000u16,
            final_drive in 3_000..=6_000u16,
            circumference in 1_500..=2_500u16,
            standstill in 10..=50u16,
            rpm in 400..=i16::MAX,
        ) {
            let config = Config {
                drivetrain: Drivetrain {
                    gear: Ratio::from_thousandths(gear),
                    final_drive: Ratio::from_thousandths(final_drive),
                    tyre_circumference: Millimetres::new(circumference),
                },
                standstill_speed: Speed::from_deci_kmh(standstill),
                ..Config::default()
            };
            if config.check().is_ok() {
                for rpm in [rpm, -rpm] {
                    prop_assert!(config.drivetrain.speed(rpm) >= config.standstill_speed);
                }
            }
        }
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
