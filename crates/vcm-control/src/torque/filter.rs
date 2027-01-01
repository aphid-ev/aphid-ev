//! The time filter of the torque request. Torque grows slowly, to spare the
//! gearbox, and falls fast.

use ecu_core::{Bounds, Duration, Instant, LowPass, MillinewtonMetres, OutOfBounds};

pub const GROWING: Bounds<Duration> = Bounds {
    name: "time constant, growing torque",
    min: Duration::from_millis(50),
    max: Duration::from_millis(1_000),
    default: Duration::from_millis(170),
};
/// The upper bound brings the largest torque below the supervisor's creep
/// allowance within its 200 ms.
pub const FALLING: Bounds<Duration> = Bounds {
    name: "time constant, falling torque",
    min: Duration::from_millis(10),
    max: Duration::from_millis(50),
    default: Duration::from_millis(50),
};

/// Below this a torque that changes its sign counts as zero, so that the new
/// one can grow.
const CROSSOVER: MillinewtonMetres = MillinewtonMetres::from_newton_metres(2);

/// The time constants of the [`TorqueFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimeConstants {
    /// For a torque that grows, in either direction.
    pub growing: Duration,
    /// For a torque that falls towards zero.
    pub falling: Duration,
}

impl TimeConstants {
    pub(super) fn check(&self) -> Result<(), OutOfBounds> {
        GROWING.check(self.growing)?;
        FALLING.check(self.falling)?;
        Ok(())
    }
}

impl Default for TimeConstants {
    fn default() -> Self {
        Self {
            growing: GROWING.default,
            falling: FALLING.default,
        }
    }
}

/// Follows the demanded torque.
#[derive(Debug, Clone)]
pub(super) struct TorqueFilter(LowPass<MillinewtonMetres>);

impl TorqueFilter {
    pub const fn new() -> Self {
        Self(LowPass::new(MillinewtonMetres::ZERO))
    }

    /// Feeds the demand at `now` and returns the filtered torque. A demand
    /// with the other sign first brings the torque to zero.
    pub fn update(
        &mut self,
        now: Instant,
        demand: MillinewtonMetres,
        constants: &TimeConstants,
    ) -> MillinewtonMetres {
        let zero = MillinewtonMetres::ZERO;
        let torque = self.0.output();
        let changes_sign = torque.min(demand) < zero && torque.max(demand) > zero;
        let target = if changes_sign { zero } else { demand };
        let constant = if target.unsigned_abs() < torque.unsigned_abs() {
            constants.falling
        } else {
            constants.growing
        };
        let filtered = self.0.update(now, target, constant);
        if changes_sign && filtered.unsigned_abs() < CROSSOVER.unsigned_abs() {
            self.0.set(zero);
        }
        self.0.output()
    }

    /// Continues from `torque`, when a limit has made it smaller.
    pub const fn set(&mut self, torque: MillinewtonMetres) {
        self.0.set(torque);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn nm(newton_metres: i16) -> MillinewtonMetres {
        MillinewtonMetres::from_newton_metres(newton_metres)
    }

    /// From one demand to another with the other sign, both ways.
    #[test]
    fn a_change_of_sign_falls_fast_to_zero_and_then_grows_slowly() {
        for (before, after) in [(nm(150), nm(-25)), (nm(-25), nm(150))] {
            let constants = TimeConstants::default();
            let mut filter = TorqueFilter::new();
            filter.set(before);
            let torques: Vec<_> = (0..200)
                .map(|step| filter.update(Instant::from_millis(step * 10), after, &constants))
                .collect();

            assert!(torques.is_sorted() || torques.iter().rev().is_sorted());
            let zero = torques.iter().position(|&torque| torque == nm(0)).unwrap();
            assert!(torques[zero - 1].unsigned_abs() >= nm(2).unsigned_abs());
            // 10 ms with 50 ms before zero, and with 170 ms after it.
            assert_eq!(torques[1].get() / 100, before.get() / 100 * 818 / 1_000);
            let grown = torques[zero + 1].get().abs_diff(after.get() * 57 / 1_000);
            assert!(grown < 100, "{grown}");
        }
    }
}
