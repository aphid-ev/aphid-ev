//! The speed of the car from that of the motor, from the `main-firmware` wiki
//! page under "Speed of the car".

use ecu_core::{Bounds, Millimetres, OutOfBounds, Ratio, Speed};

/// The gear that the gearbox is locked in. The default is second gear, and
/// has not been checked.
pub const GEAR_RATIO: Bounds<Ratio> = Bounds {
    name: "gear ratio",
    min: Ratio::from_thousandths(500),
    max: Ratio::from_thousandths(4_000),
    default: Ratio::from_thousandths(2_060),
};
/// The default has not been checked.
pub const FINAL_DRIVE_RATIO: Bounds<Ratio> = Bounds {
    name: "final drive ratio",
    min: Ratio::from_thousandths(3_000),
    max: Ratio::from_thousandths(6_000),
    default: Ratio::from_thousandths(4_375),
};
/// How far the car rolls in one turn of the wheel. The default has not been
/// measured.
pub const TYRE_CIRCUMFERENCE: Bounds<Millimetres> = Bounds {
    name: "tyre circumference",
    min: Millimetres::new(1_500),
    max: Millimetres::new(2_500),
    default: Millimetres::new(2_000),
};

/// What is between the motor and the road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Drivetrain {
    /// See [`GEAR_RATIO`].
    pub gear: Ratio,
    /// See [`FINAL_DRIVE_RATIO`].
    pub final_drive: Ratio,
    /// See [`TYRE_CIRCUMFERENCE`].
    pub tyre_circumference: Millimetres,
}

impl Drivetrain {
    /// Checks the three values against their bounds.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        GEAR_RATIO.check(self.gear)?;
        FINAL_DRIVE_RATIO.check(self.final_drive)?;
        TYRE_CIRCUMFERENCE.check(self.tyre_circumference)?;
        Ok(())
    }

    /// The speed of the car, whichever way the motor turns, rounded down to
    /// 0.1 km/h.
    pub fn speed(&self, motor_rpm: i16) -> Speed {
        // 1 mm per minute is 0.0006 in units of 0.1 km/h, and the two ratios
        // together are in millionths.
        let motor = u64::from(motor_rpm.unsigned_abs()) * u64::from(self.tyre_circumference.get());
        let ratio =
            u64::from(self.gear.as_thousandths()) * u64::from(self.final_drive.as_thousandths());
        // The bounds keep the ratio above zero.
        let deci_kmh = (motor * 600).checked_div(ratio).unwrap_or(u64::MAX);
        Speed::from_deci_kmh(u16::try_from(deci_kmh).unwrap_or(u16::MAX))
    }
}

impl Default for Drivetrain {
    fn default() -> Self {
        Self {
            gear: GEAR_RATIO.default,
            final_drive: FINAL_DRIVE_RATIO.default,
            tyre_circumference: TYRE_CIRCUMFERENCE.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One turn of the motor rolls the car 0.5 m, so 100 rpm is 3 km/h.
    const ROUND: Drivetrain = Drivetrain {
        gear: Ratio::from_thousandths(1_000),
        final_drive: Ratio::from_thousandths(4_000),
        tyre_circumference: Millimetres::new(2_000),
    };

    #[test]
    fn the_speed_follows_the_motor_in_either_direction() {
        for (rpm, deci_kmh) in [(0, 0), (100, 30), (1_000, 300), (3_000, 900)] {
            let speed = Speed::from_deci_kmh(deci_kmh);
            assert_eq!(ROUND.speed(rpm), speed, "{rpm} rpm");
            assert_eq!(ROUND.speed(-rpm), speed, "-{rpm} rpm");
        }
    }

    #[test]
    fn the_speed_is_rounded_down() {
        assert_eq!(ROUND.speed(99), Speed::from_deci_kmh(29));
    }

    /// The wiki page gives 75 rpm for each km/h with the defaults, and 46 in
    /// third gear.
    #[test]
    fn the_defaults_give_the_speeds_of_the_wiki_page() {
        let second = Drivetrain::default();
        let third = Drivetrain {
            gear: Ratio::from_thousandths(1_260),
            ..second
        };
        for (drivetrain, rpm) in [(second, 7_511), (third, 4_595)] {
            assert_eq!(drivetrain.speed(rpm), Speed::from_deci_kmh(1_000));
        }
    }

    #[test]
    fn a_value_outside_its_bounds_is_refused() {
        let good = Drivetrain::default();
        assert_eq!(good.check(), Ok(()));
        for bad in [
            Drivetrain {
                gear: Ratio::from_thousandths(499),
                ..good
            },
            Drivetrain {
                final_drive: Ratio::from_thousandths(6_001),
                ..good
            },
            Drivetrain {
                tyre_circumference: Millimetres::new(1_499),
                ..good
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }

    /// Nothing panics or wraps, not even with values that the check refuses.
    #[test]
    fn a_speed_that_does_not_fit_stops_at_the_largest() {
        for ratio in [0, 1] {
            let absurd = Drivetrain {
                gear: Ratio::from_thousandths(ratio),
                final_drive: Ratio::from_thousandths(1),
                tyre_circumference: Millimetres::new(u16::MAX),
            };
            assert_eq!(absurd.speed(i16::MIN), Speed::from_deci_kmh(u16::MAX));
        }
    }
}
