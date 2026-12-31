//! The regeneration, which fades out before the car stops.

use ecu_core::{Bounds, Fraction, MillinewtonMetres, OutOfBounds, Speed};

pub const RELEASED: Bounds<MillinewtonMetres> = Bounds {
    name: "regeneration, pedal released",
    min: MillinewtonMetres::ZERO,
    max: MillinewtonMetres::from_newton_metres(60),
    default: MillinewtonMetres::from_newton_metres(25),
};
pub const BRAKING: Bounds<MillinewtonMetres> = Bounds {
    name: "regeneration, brake applied",
    default: MillinewtonMetres::from_newton_metres(40),
    ..RELEASED
};
pub const FULL_FROM: Bounds<Speed> = Bounds {
    name: "speed from which the regeneration has its full value",
    min: Speed::from_kmh(5),
    max: Speed::from_kmh(20),
    default: Speed::from_kmh(10),
};
pub const ZERO_BELOW: Bounds<Speed> = Bounds {
    name: "speed below which the regeneration is zero",
    min: Speed::from_kmh(3),
    max: Speed::from_kmh(10),
    default: Speed::from_kmh(5),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Regeneration {
    /// With the pedal released.
    pub released: MillinewtonMetres,
    /// With a brake applied. No regeneration is larger.
    pub braking: MillinewtonMetres,
    /// See [`FULL_FROM`].
    pub full_from: Speed,
    /// See [`ZERO_BELOW`].
    pub zero_below: Speed,
}

impl Regeneration {
    pub(super) fn check(&self) -> Result<(), OutOfBounds> {
        RELEASED.check(self.released)?;
        BRAKING.check(self.braking)?;
        FULL_FROM.check(self.full_from)?;
        ZERO_BELOW.check(self.zero_below)?;
        if self.released > self.braking {
            return Err(OutOfBounds {
                parameter: BRAKING.name,
            });
        }
        if self.zero_below >= self.full_from {
            return Err(OutOfBounds {
                parameter: ZERO_BELOW.name,
            });
        }
        Ok(())
    }

    /// The part of the regeneration that is left at `speed`.
    pub(super) fn left_at(&self, speed: Speed) -> Fraction {
        speed.progress(self.zero_below, self.full_from)
    }
}

impl Default for Regeneration {
    fn default() -> Self {
        Self {
            released: RELEASED.default,
            braking: BRAKING.default,
            full_from: FULL_FROM.default,
            zero_below: ZERO_BELOW.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fades_out_before_the_car_stops() {
        let regeneration = Regeneration::default();
        for (deci_kmh, percent) in [(0, 0), (50, 0), (75, 50), (100, 100), (900, 100)] {
            assert_eq!(
                regeneration.left_at(Speed::from_deci_kmh(deci_kmh)),
                Fraction::from_percent(percent),
                "{deci_kmh}"
            );
        }
    }
}
