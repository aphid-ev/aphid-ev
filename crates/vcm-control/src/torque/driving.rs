//! The largest driving torque, and the speed limit that lets it fade.

use ecu_core::{Bounds, MillinewtonMetres, OutOfBounds, Speed};

/// The driving torque in one direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DrivingLimits {
    pub maximum: MillinewtonMetres,
    /// The driving torque falls evenly from here on.
    pub limit_start: Speed,
    /// The driving torque is zero from here on.
    pub limit_end: Speed,
}

impl DrivingLimits {
    pub(super) fn at(&self, speed: Speed) -> MillinewtonMetres {
        self.maximum
            * speed
                .progress(self.limit_start, self.limit_end)
                .complement()
    }
}

/// The bounds of the [`DrivingLimits`] in one direction.
#[derive(Debug, Clone, Copy)]
pub struct DrivingBounds {
    pub maximum: Bounds<MillinewtonMetres>,
    pub limit_start: Bounds<Speed>,
    pub limit_end: Bounds<Speed>,
}

/// The largest torque leaves the supervisor's ceiling of 210 Nm a margin.
pub const FORWARD: DrivingBounds = DrivingBounds {
    maximum: Bounds {
        name: "maximum torque forward",
        min: MillinewtonMetres::ZERO,
        max: MillinewtonMetres::from_newton_metres(200),
        default: MillinewtonMetres::from_newton_metres(150),
    },
    limit_start: Bounds {
        name: "speed limit forward, start",
        min: Speed::from_kmh(10),
        max: Speed::from_kmh(120),
        default: Speed::from_kmh(90),
    },
    limit_end: Bounds {
        name: "speed limit forward, end",
        min: Speed::from_kmh(10),
        max: Speed::from_kmh(120),
        default: Speed::from_kmh(100),
    },
};

pub const REVERSE: DrivingBounds = DrivingBounds {
    maximum: Bounds {
        name: "maximum torque in reverse",
        default: MillinewtonMetres::from_newton_metres(75),
        ..FORWARD.maximum
    },
    limit_start: Bounds {
        name: "speed limit in reverse, start",
        min: Speed::from_kmh(5),
        max: Speed::from_kmh(30),
        default: Speed::from_kmh(15),
    },
    limit_end: Bounds {
        name: "speed limit in reverse, end",
        min: Speed::from_kmh(5),
        max: Speed::from_kmh(30),
        default: Speed::from_kmh(20),
    },
};

impl DrivingBounds {
    pub(super) fn check(&self, limits: &DrivingLimits) -> Result<(), OutOfBounds> {
        self.maximum.check(limits.maximum)?;
        self.limit_start.check(limits.limit_start)?;
        self.limit_end.check(limits.limit_end)?;
        if limits.limit_start >= limits.limit_end {
            return Err(OutOfBounds {
                parameter: self.limit_end.name,
            });
        }
        Ok(())
    }

    pub const fn default_limits(&self) -> DrivingLimits {
        DrivingLimits {
            maximum: self.maximum.default,
            limit_start: self.limit_start.default,
            limit_end: self.limit_end.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_torque_falls_evenly_to_zero() {
        let limits = FORWARD.default_limits();
        for (kmh, newton_metres) in [(0, 150), (90, 150), (95, 75), (100, 0), (150, 0)] {
            let expected = MillinewtonMetres::from_newton_metres(newton_metres);
            assert_eq!(limits.at(Speed::from_kmh(kmh)), expected, "{kmh} km/h");
        }
    }
}
