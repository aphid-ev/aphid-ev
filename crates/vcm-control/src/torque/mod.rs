//! The torque request, from the `main-firmware` wiki page under "Torque".
//!
//! Each part has a module with its parameters and their bounds: the
//! [`pedal_map`], the [`driving`] torque with the speed limit, the
//! [`regeneration`], the [`battery`] limits and the time [`filter`].
//! [`TorqueControl`] puts them together.
//!
//! Safety-relevant: with a brake applied there is no driving torque, and
//! without a valid pedal signal, motor speed or battery limit there is no
//! torque at all. The filter delays none of these.

use aphid_can::Direction;
use ecu_core::{Fraction, Instant, MillinewtonMetres, OutOfBounds, Speed};
use vcm_common::accelerator::RELEASED;
use vcm_common::torque::STANDSTILL_RPM;

use crate::driver::PedalCalibration;
use crate::speed::Drivetrain;

pub mod battery;
pub mod driving;
pub mod filter;
pub mod pedal_map;
pub mod regeneration;

use battery::{BatteryLimits, Losses};
use driving::DrivingLimits;
use filter::{TimeConstants, TorqueFilter};
use pedal_map::{PedalDemand, PedalMap};
use regeneration::Regeneration;

/// The parameters of the torque request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TorqueParameters {
    pub forward: DrivingLimits,
    pub reverse: DrivingLimits,
    pub pedal_map: PedalMap,
    pub regeneration: Regeneration,
    pub time_constants: TimeConstants,
    pub losses: Losses,
}

impl TorqueParameters {
    /// Checks every parameter against its bounds, and the rules between them.
    /// `pedal` and `drivetrain` have passed their own checks.
    pub fn check(
        &self,
        pedal: &PedalCalibration,
        drivetrain: &Drivetrain,
    ) -> Result<(), OutOfBounds> {
        driving::FORWARD.check(&self.forward)?;
        driving::REVERSE.check(&self.reverse)?;
        self.pedal_map.check()?;
        self.regeneration.check()?;
        self.time_constants.check()?;
        self.losses.check()?;

        // Below its standstill limit the supervisor takes regeneration as
        // accelerating torque.
        if drivetrain.speed(STANDSTILL_RPM.cast_signed()) > self.regeneration.zero_below {
            return Err(OutOfBounds {
                parameter: regeneration::ZERO_BELOW.name,
            });
        }
        // The supervisor takes the pedal as released below this position.
        if pedal.signal_at(self.pedal_map.drive_start) < RELEASED {
            return Err(OutOfBounds {
                parameter: pedal_map::DRIVE_START.name,
            });
        }
        Ok(())
    }

    /// The torque that the driver asks for, positive to accelerate and negative
    /// to brake in the selected direction.
    fn demand(&self, drive: &Drive, driving: &DrivingLimits, motion: &Motion) -> MillinewtonMetres {
        let regeneration = if drive.brake_applied {
            self.regeneration.braking
        } else {
            match self.pedal_map.demand(drive.pedal) {
                PedalDemand::Regeneration(part) => self.regeneration.released * part,
                PedalDemand::Driving(part) if motion.is_with_the_direction() => {
                    return driving.at(motion.speed) * part;
                }
                PedalDemand::Driving(part) => return driving.maximum * part,
            }
        };
        -(regeneration * self.regeneration_left(motion))
    }

    /// The part of the regeneration that is left. While the car rolls against
    /// the selected direction it would accelerate the car.
    fn regeneration_left(&self, motion: &Motion) -> Fraction {
        if motion.is_with_the_direction() {
            self.regeneration.left_at(motion.speed)
        } else {
            Fraction::ZERO
        }
    }

    /// `torque` within what is allowed now. The filter does not delay this.
    fn limited(
        &self,
        torque: MillinewtonMetres,
        drive: &Drive,
        motion: &Motion,
    ) -> MillinewtonMetres {
        let most_driving = if drive.brake_applied {
            MillinewtonMetres::ZERO
        } else {
            drive.battery.driving(motion.rpm, &self.losses)
        };
        let most_regeneration = (self.regeneration.braking * self.regeneration_left(motion))
            .min(drive.battery.regeneration(motion.rpm));
        torque.min(most_driving).max(-most_regeneration)
    }
}

impl Default for TorqueParameters {
    fn default() -> Self {
        Self {
            forward: driving::FORWARD.default_limits(),
            reverse: driving::REVERSE.default_limits(),
            pedal_map: PedalMap::default(),
            regeneration: Regeneration::default(),
            time_constants: TimeConstants::default(),
            losses: Losses::default(),
        }
    }
}

/// What the torque depends on while the car drives, with every value known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drive {
    pub direction: Direction,
    /// The travel of the pedal, zero while its home switch is closed.
    pub pedal: Fraction,
    pub brake_applied: bool,
    /// The speed of the motor, positive forward.
    pub motor_rpm: i16,
    pub battery: BatteryLimits,
}

/// How the car moves, seen in the selected direction.
struct Motion {
    /// Negative while the car rolls against the selected direction.
    rpm: i32,
    speed: Speed,
}

impl Motion {
    fn is_with_the_direction(&self) -> bool {
        self.rpm > 0
    }
}

/// Follows the torque that the driver asks for, with a filter over time.
#[derive(Debug, Clone)]
pub struct TorqueControl {
    /// Its torque is positive to accelerate and negative to brake in the
    /// selected direction.
    filter: TorqueFilter,
}

impl TorqueControl {
    pub const fn new() -> Self {
        Self {
            filter: TorqueFilter::new(),
        }
    }

    /// Runs one step and returns the torque to request, positive forward.
    /// `drive` is `None` when the car does not drive or a value is not known,
    /// and the torque is then zero at once.
    pub fn step(
        &mut self,
        now: Instant,
        drive: Option<&Drive>,
        parameters: &TorqueParameters,
        drivetrain: &Drivetrain,
    ) -> MillinewtonMetres {
        let selected = drive.and_then(|drive| match drive.direction {
            Direction::Neutral => None,
            Direction::Drive => Some((drive, &parameters.forward, 1)),
            Direction::Reverse => Some((drive, &parameters.reverse, -1)),
        });
        let Some((drive, driving, sign)) = selected else {
            *self = Self::new();
            return MillinewtonMetres::ZERO;
        };

        let motion = Motion {
            rpm: i32::from(drive.motor_rpm) * sign,
            speed: drivetrain.speed(drive.motor_rpm),
        };
        let demand = parameters.demand(drive, driving, &motion);
        let filtered = self.filter.update(now, demand, &parameters.time_constants);
        let torque = parameters.limited(filtered, drive, &motion);
        self.filter.set(torque);
        if sign > 0 { torque } else { -torque }
    }
}

impl Default for TorqueControl {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::{Duration, Milliamperes};

    const fn nm(newton_metres: i16) -> MillinewtonMetres {
        MillinewtonMetres::from_newton_metres(newton_metres)
    }

    fn check(parameters: &TorqueParameters) -> Result<(), OutOfBounds> {
        parameters.check(&PedalCalibration::default(), &Drivetrain::default())
    }

    #[test]
    fn the_default_parameters_pass_their_check() {
        assert_eq!(check(&TorqueParameters::default()), Ok(()));
    }

    #[test]
    fn a_parameter_outside_its_bounds_or_against_a_rule_is_refused() {
        type Change = fn(&mut TorqueParameters);
        let refused: [(Change, &str); 20] = [
            (
                |p| p.forward.maximum = nm(201),
                driving::FORWARD.maximum.name,
            ),
            (
                |p| p.reverse.maximum = nm(-1),
                driving::REVERSE.maximum.name,
            ),
            (
                |p| p.forward.limit_start = Speed::from_kmh(9),
                driving::FORWARD.limit_start.name,
            ),
            (
                |p| p.forward.limit_end = Speed::from_kmh(121),
                driving::FORWARD.limit_end.name,
            ),
            (
                |p| p.reverse.limit_start = Speed::from_kmh(4),
                driving::REVERSE.limit_start.name,
            ),
            (
                |p| p.reverse.limit_end = Speed::from_kmh(31),
                driving::REVERSE.limit_end.name,
            ),
            (
                |p| p.pedal_map.drive_start = Fraction::from_percent(9),
                pedal_map::DRIVE_START.name,
            ),
            (
                |p| p.pedal_map.shape = Fraction::from_percent(101),
                pedal_map::SHAPE.name,
            ),
            (
                |p| p.regeneration.released = nm(61),
                regeneration::RELEASED.name,
            ),
            (
                |p| p.regeneration.braking = nm(61),
                regeneration::BRAKING.name,
            ),
            (
                |p| p.regeneration.full_from = Speed::from_kmh(21),
                regeneration::FULL_FROM.name,
            ),
            (
                |p| p.regeneration.zero_below = Speed::from_kmh(2),
                regeneration::ZERO_BELOW.name,
            ),
            (
                |p| p.time_constants.growing = Duration::from_millis(49),
                filter::GROWING.name,
            ),
            (
                |p| p.time_constants.falling = Duration::from_millis(51),
                filter::FALLING.name,
            ),
            (
                |p| p.losses.efficiency = Fraction::from_percent(96),
                battery::EFFICIENCY.name,
            ),
            (
                |p| p.losses.dcdc_current = Milliamperes::new(-1),
                battery::DCDC_CURRENT.name,
            ),
            // Each within its bounds.
            (
                |p| p.forward.limit_start = Speed::from_kmh(100),
                driving::FORWARD.limit_end.name,
            ),
            (
                |p| p.reverse.limit_start = Speed::from_kmh(20),
                driving::REVERSE.limit_end.name,
            ),
            (
                |p| p.regeneration.released = nm(41),
                regeneration::BRAKING.name,
            ),
            (
                |p| p.regeneration.zero_below = Speed::from_kmh(10),
                regeneration::ZERO_BELOW.name,
            ),
        ];
        for (change, name) in refused {
            let mut parameters = TorqueParameters::default();
            change(&mut parameters);
            assert_eq!(check(&parameters), Err(OutOfBounds { parameter: name }));
        }
    }

    /// Otherwise the supervisor takes the pedal as released while the car drives.
    #[test]
    fn the_driving_torque_starts_above_the_released_limit_of_the_supervisor() {
        // The torque would start at 5 + 15 % of 90, which is 18.5 %.
        let low = PedalCalibration {
            rest: Fraction::from_percent(5),
            full: Fraction::from_percent(95),
        };
        let mut parameters = TorqueParameters::default();
        let refused = Err(OutOfBounds {
            parameter: pedal_map::DRIVE_START.name,
        });
        assert_eq!(parameters.check(&low, &Drivetrain::default()), refused);
        parameters.pedal_map.drive_start = Fraction::from_percent(17);
        assert_eq!(parameters.check(&low, &Drivetrain::default()), Ok(()));
    }

    /// Below 200 rpm the supervisor takes regeneration as accelerating torque. In
    /// first gear that is 1.4 km/h, and with a long gear more than 3 km/h.
    #[test]
    fn the_regeneration_ends_above_the_standstill_limit_of_the_supervisor() {
        let long = Drivetrain {
            gear: ecu_core::Ratio::from_thousandths(890),
            ..Drivetrain::default()
        };
        let pedal = PedalCalibration::default();
        let mut parameters = TorqueParameters::default();
        assert_eq!(
            parameters.check(&pedal, &long),
            Err(OutOfBounds {
                parameter: regeneration::ZERO_BELOW.name
            })
        );
        parameters.regeneration.zero_below = Speed::from_kmh(7);
        assert_eq!(parameters.check(&pedal, &long), Ok(()));
    }
}
