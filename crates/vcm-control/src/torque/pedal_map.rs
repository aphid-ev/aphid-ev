//! The pedal map: how much torque the driver asks for with the pedal.

use ecu_core::{Bounds, Fraction, OutOfBounds};

/// The pedal travel where the driving torque starts.
pub const DRIVE_START: Bounds<Fraction> = Bounds {
    name: "travel where the driving torque starts",
    min: Fraction::from_percent(10),
    max: Fraction::from_percent(30),
    default: Fraction::from_percent(15),
};
/// Zero gives a linear pedal, and one a quadratic one.
pub const SHAPE: Bounds<Fraction> = Bounds {
    name: "shape of the pedal map",
    min: Fraction::ZERO,
    max: Fraction::ONE,
    default: Fraction::from_percent(40),
};

/// What a position of the pedal asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PedalDemand {
    /// A part of the regeneration with a released pedal.
    Regeneration(Fraction),
    /// A part of the largest driving torque.
    Driving(Fraction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PedalMap {
    /// See [`DRIVE_START`].
    pub drive_start: Fraction,
    /// See [`SHAPE`].
    pub shape: Fraction,
}

impl PedalMap {
    pub(super) fn check(&self) -> Result<(), OutOfBounds> {
        DRIVE_START.check(self.drive_start)?;
        SHAPE.check(self.shape)?;
        Ok(())
    }

    pub(super) fn demand(&self, pedal: Fraction) -> PedalDemand {
        let pedal = pedal.as_hundredths_of_percent();
        let start = self.drive_start.as_hundredths_of_percent();
        if pedal < start {
            let pressed = Fraction::progress(pedal, 0, start);
            PedalDemand::Regeneration(pressed.complement())
        } else {
            let whole = Fraction::ONE.as_hundredths_of_percent();
            let travel = Fraction::progress(pedal, start, whole);
            let linear = self.shape.complement() * travel;
            let quadratic = self.shape * (travel * travel);
            PedalDemand::Driving(linear + quadratic)
        }
    }
}

impl Default for PedalMap {
    fn default() -> Self {
        Self {
            drive_start: DRIVE_START.default,
            shape: SHAPE.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn percent(percent: u16) -> Fraction {
        Fraction::from_percent(percent)
    }

    #[test]
    fn the_regeneration_ends_where_the_driving_torque_starts() {
        let map = PedalMap {
            drive_start: percent(20),
            shape: percent(40),
        };
        for (pedal, expected) in [
            (0, PedalDemand::Regeneration(percent(100))),
            (5, PedalDemand::Regeneration(percent(75))),
            (20, PedalDemand::Driving(percent(0))),
            // Half of the travel: 0.6 / 2 + 0.4 / 4.
            (60, PedalDemand::Driving(percent(40))),
            (100, PedalDemand::Driving(percent(100))),
        ] {
            assert_eq!(map.demand(percent(pedal)), expected, "{pedal} %");
        }
    }

    #[test]
    fn the_shape_goes_from_linear_to_quadratic() {
        for (shape, expected) in [(0, 50), (100, 25)] {
            let map = PedalMap {
                drive_start: percent(20),
                shape: percent(shape),
            };
            let demand = map.demand(percent(60));
            assert_eq!(demand, PedalDemand::Driving(percent(expected)));
        }
    }
}
