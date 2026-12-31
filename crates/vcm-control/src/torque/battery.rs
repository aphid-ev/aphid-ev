//! The torque that keeps the current within the limits of the battery.

use ecu_core::{Bounds, Fraction, Milliamperes, MillinewtonMetres, Millivolts, OutOfBounds};

pub const EFFICIENCY: Bounds<Fraction> = Bounds {
    name: "lowest efficiency",
    min: Fraction::from_percent(50),
    max: Fraction::from_percent(95),
    default: Fraction::from_percent(80),
};
pub const DCDC_CURRENT: Bounds<Milliamperes> = Bounds {
    name: "current of the DC-DC converter",
    min: Milliamperes::ZERO,
    max: Milliamperes::new(20_000),
    default: Milliamperes::new(5_000),
};

/// The part of the discharge current that does not become torque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Losses {
    /// The lowest efficiency of the motor and the inverter together.
    pub efficiency: Fraction,
    /// See [`DCDC_CURRENT`].
    pub dcdc_current: Milliamperes,
}

impl Losses {
    pub(super) fn check(&self) -> Result<(), OutOfBounds> {
        EFFICIENCY.check(self.efficiency)?;
        DCDC_CURRENT.check(self.dcdc_current)?;
        Ok(())
    }
}

impl Default for Losses {
    fn default() -> Self {
        Self {
            efficiency: EFFICIENCY.default,
            dcdc_current: DCDC_CURRENT.default,
        }
    }
}

/// What the battery takes and gives. It limits the current, so the torque that
/// is left falls as the motor turns faster.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatteryLimits {
    /// The voltage of the DC link.
    pub voltage: Millivolts,
    /// The lower discharge limit of the two packs.
    pub discharge: Milliamperes,
    /// The lower charge limit of the two packs.
    pub charge: Milliamperes,
}

impl BatteryLimits {
    /// The most driving torque at `rpm`.
    pub(super) fn driving(&self, rpm: i32, losses: &Losses) -> MillinewtonMetres {
        self.torque(self.discharge - losses.dcdc_current, rpm) * losses.efficiency
    }

    /// The most regeneration at `rpm`, as a positive torque. The losses only
    /// make the current smaller.
    pub(super) fn regeneration(&self, rpm: i32) -> MillinewtonMetres {
        self.torque(self.charge, rpm)
    }

    /// The torque at the shaft for `current` at `rpm` with no losses. A motor
    /// that stands still needs no power, but no current still gives no torque.
    fn torque(&self, current: Milliamperes, rpm: i32) -> MillinewtonMetres {
        let milliwatts = i64::from(current.get().max(0)) * i64::from(self.voltage.get()) / 1_000;
        // One rpm is pi / 30 rad/s, and 30 / pi is 9.5493.
        let torque = milliwatts * 95_493 / (10_000 * i64::from(rpm.unsigned_abs().max(1)));
        MillinewtonMetres::new(i32::try_from(torque).unwrap_or(i32::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: BatteryLimits = BatteryLimits {
        voltage: Millivolts::new(360_000),
        discharge: Milliamperes::new(105_000),
        charge: Milliamperes::new(30_000),
    };

    /// P = U * I and P = M * w: 100 A at 360 V are 36 kW, which is 85.94 Nm at
    /// 4000 rpm.
    #[test]
    fn the_power_of_the_battery_gives_the_torque() {
        let driving = LIMITS.driving(4_000, &Losses::default());
        // 0.8 of it is left for the shaft, after the 5 A of the converter.
        assert_eq!(driving, MillinewtonMetres::new(68_754));
        // The motor turns either way.
        assert_eq!(LIMITS.driving(-4_000, &Losses::default()), driving);
        let regeneration = LIMITS.regeneration(4_000);
        assert_eq!(regeneration, MillinewtonMetres::new(25_783));
    }

    #[test]
    fn no_current_gives_no_torque_at_any_speed() {
        for current in [-1_000, 0, 5_000] {
            let empty = BatteryLimits {
                discharge: Milliamperes::new(current),
                charge: Milliamperes::new(current.min(0)),
                ..LIMITS
            };
            for rpm in [0, 1, 4_000] {
                let driving = empty.driving(rpm, &Losses::default());
                assert_eq!(driving, MillinewtonMetres::ZERO);
                assert_eq!(empty.regeneration(rpm), MillinewtonMetres::ZERO);
            }
        }
    }
}
