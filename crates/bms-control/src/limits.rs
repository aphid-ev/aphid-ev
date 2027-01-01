//! The current that the cells can take, which each BMS reports to the VCM.
//!
//! Safety-relevant: the VCM keeps the torque and the charger within these
//! limits. The protection of the cells does not depend on them. The `bms`
//! wiki page has the rules under "Current limits".

use core::ops::Div;

use aphid_can::Celsius;
use ecu_core::{Bounds, Duration, Fraction, Instant, Milliamperes, Millivolts, OutOfBounds};

use crate::measurements::{CellSample, Measured, PackSample};
use crate::protection::{AllowedTemperatures, ProtectionConfig};

/// How fast a reported limit falls, in A/s, which is mA/ms.
pub const FALL_RATE: u32 = 500;
/// How fast it rises, in A/s.
pub const RISE_RATE: u32 = 50;

/// The largest discharge current. The main fuse is for 250 A.
pub const DISCHARGE_MAXIMUM: Bounds<Milliamperes> = Bounds {
    name: "discharge maximum",
    min: Milliamperes::ZERO,
    max: Milliamperes::new(250_000),
    default: Milliamperes::new(250_000),
};
/// The largest charge current. It can only be set lower than the default,
/// until the datasheet of the cells is known.
pub const CHARGE_MAXIMUM: Bounds<Milliamperes> = Bounds {
    name: "charge maximum",
    min: Milliamperes::ZERO,
    max: Milliamperes::new(100_000),
    default: Milliamperes::new(100_000),
};

/// The voltage that a discharge may bring the lowest cell to.
/// [`LimitConfig::check`] also keeps the voltages inside the open requests.
pub const LOWEST_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "lowest cell voltage",
    min: Millivolts::new(3_000),
    max: Millivolts::new(3_500),
    default: Millivolts::new(3_200),
};
/// Below this the discharge limit falls at once.
pub const LOW_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "cell voltage for a fast fall of the discharge limit",
    default: Millivolts::new(3_100),
    ..LOWEST_VOLTAGE
};
/// The voltage that a charge may bring the highest cell to.
pub const HIGHEST_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "highest cell voltage",
    min: Millivolts::new(3_800),
    max: Millivolts::new(4_150),
    default: Millivolts::new(4_100),
};
/// Above this the charge limit falls at once.
pub const HIGH_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "cell voltage for a fast fall of the charge limit",
    default: Millivolts::new(4_130),
    ..HIGHEST_VOLTAGE
};

/// An entry of the resistance table. Below the lower bound the limit could
/// swing, because a cell pair has about 0.7 mΩ after 10 s.
pub const RESISTANCE: Bounds<Microohms> = Bounds {
    name: "cell resistance",
    min: Microohms::new(500),
    max: Microohms::new(20_000),
    default: Microohms::new(1_000),
};

pub(crate) const fn celsius(degrees: i8) -> Celsius {
    match Celsius::from_degrees(degrees) {
        Some(temperature) => temperature,
        None => Celsius::ZERO,
    }
}

/// A resistance in µΩ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Microohms(u32);

impl Microohms {
    pub const fn new(microohms: u32) -> Self {
        Self(microohms)
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    pub const fn as_ohms(self) -> f32 {
        self.0 as f32 / 1_000_000.0
    }
}

/// The current that gives this voltage over the resistance, rounded down.
/// It saturates, also for no resistance.
impl Div<Microohms> for Millivolts {
    type Output = Milliamperes;

    fn div(self, resistance: Microohms) -> Milliamperes {
        let current = u64::from(self.get())
            .saturating_mul(1_000_000)
            .checked_div(u64::from(resistance.0));
        let current = current.and_then(|current| i32::try_from(current).ok());
        Milliamperes::new(current.unwrap_or(i32::MAX))
    }
}

/// The resistance of a cell pair, which is higher in a cold cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ResistanceTable(pub [Microohms; 5]);

impl ResistanceTable {
    /// Where the entries are, in °C.
    pub const TEMPERATURES: [i8; 5] = [-10, 0, 10, 25, 40];

    /// The resistance at `temperature`, on a straight line between the
    /// entries. Outside them it is that of the nearest one.
    fn at(&self, temperature: Celsius) -> Microohms {
        let degrees = i64::from(temperature.as_degrees());
        let entries = Self::TEMPERATURES.into_iter().map(i64::from).zip(self.0);
        let mut before: Option<(i64, Microohms)> = None;
        for (end, high) in entries {
            if let Some((start, Microohms(low))) = before
                && degrees < end
            {
                let (low, high) = (i64::from(low), i64::from(high.0));
                // Also for a temperature below the first entry.
                let part = (degrees - start).max(0);
                let resistance = low + (high - low) * part / (end - start);
                return Microohms(u32::try_from(resistance).unwrap_or(u32::MAX));
            }
            before = Some((end, high));
        }
        before.map_or(RESISTANCE.max, |(_, last)| last)
    }

    fn check(&self) -> Result<(), OutOfBounds> {
        self.0
            .into_iter()
            .try_for_each(|entry| RESISTANCE.check(entry).map(|_| ()))
    }
}

/// None of the values has been measured. The cold ones are high by
/// assumption, because a value that is too low is the unsafe side.
impl Default for ResistanceTable {
    fn default() -> Self {
        Self([4_000, 3_000, 2_000, 1_000, 1_000].map(Microohms))
    }
}

/// The temperatures at which the cells take the full current, and at which
/// they take none. Between them the maximum follows a straight line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TemperatureRange {
    /// Zero at this and below.
    pub zero_low: Celsius,
    pub full_from: Celsius,
    pub full_to: Celsius,
    /// Zero at this and above.
    pub zero_high: Celsius,
}

impl TemperatureRange {
    /// The part of the maximum that is left when `value` is on its way from
    /// `full` to `zero`, which is the lower one.
    fn part(value: i32, zero: i32, full: i32) -> Fraction {
        if value >= full {
            Fraction::ONE
        } else if value <= zero {
            Fraction::ZERO
        } else {
            let one = i32::from(Fraction::ONE.as_hundredths_of_percent());
            let part = (value - zero) * one / (full - zero);
            Fraction::from_hundredths_of_percent(u16::try_from(part).unwrap_or(0))
        }
    }

    /// The part of the maximum for a pack with these sensors.
    fn fraction(&self, coldest: Celsius, warmest: Celsius) -> Fraction {
        let degrees = |temperature: Celsius| i32::from(temperature.as_degrees());
        let cold = Self::part(
            degrees(coldest),
            degrees(self.zero_low),
            degrees(self.full_from),
        );
        let warm = Self::part(
            -degrees(warmest),
            -degrees(self.zero_high),
            -degrees(self.full_to),
        );
        cold.min(warm)
    }

    /// Checks that the temperatures rise and lie within `allowed`, which are
    /// those of the open requests.
    fn check(
        &self,
        parameter: &'static str,
        allowed: AllowedTemperatures,
    ) -> Result<(), OutOfBounds> {
        if allowed.low <= self.zero_low
            && self.zero_low < self.full_from
            && self.full_from <= self.full_to
            && self.full_to < self.zero_high
            && self.zero_high <= allowed.high
        {
            Ok(())
        } else {
            Err(OutOfBounds { parameter })
        }
    }
}

/// The parameters of the current limits.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LimitConfig {
    pub discharge_maximum: Milliamperes,
    pub charge_maximum: Milliamperes,
    pub discharge_temperatures: TemperatureRange,
    pub charge_temperatures: TemperatureRange,
    /// See [`LOWEST_VOLTAGE`], [`LOW_VOLTAGE`], [`HIGHEST_VOLTAGE`] and
    /// [`HIGH_VOLTAGE`].
    pub lowest_voltage: Millivolts,
    pub low_voltage: Millivolts,
    pub highest_voltage: Millivolts,
    pub high_voltage: Millivolts,
    /// Of a cell pair. The limit swings if it is less than half of the real
    /// resistance.
    pub resistance: ResistanceTable,
}

impl LimitConfig {
    /// Checks every parameter against its bounds, and the rules between
    /// them. A limit has to act before the open request in `protection`.
    pub fn check(&self, protection: &ProtectionConfig) -> Result<(), OutOfBounds> {
        DISCHARGE_MAXIMUM.check(self.discharge_maximum)?;
        CHARGE_MAXIMUM.check(self.charge_maximum)?;
        self.discharge_temperatures
            .check("discharge temperatures", protection.discharge_temperatures)?;
        self.charge_temperatures
            .check("charge temperatures", protection.charge_temperatures)?;
        LOWEST_VOLTAGE.check(self.lowest_voltage)?;
        HIGHEST_VOLTAGE.check(self.highest_voltage)?;
        // The fast falls come after the limits, on the way to the open
        // requests.
        Bounds {
            min: protection.open_voltage_low,
            max: self.lowest_voltage,
            ..LOW_VOLTAGE
        }
        .check(self.low_voltage)?;
        Bounds {
            min: self.highest_voltage,
            max: protection.open_voltage_high,
            ..HIGH_VOLTAGE
        }
        .check(self.high_voltage)?;
        self.resistance.check()
    }
}

impl Default for LimitConfig {
    fn default() -> Self {
        Self {
            discharge_maximum: DISCHARGE_MAXIMUM.default,
            charge_maximum: CHARGE_MAXIMUM.default,
            discharge_temperatures: TemperatureRange {
                zero_low: celsius(-18),
                full_from: celsius(0),
                full_to: celsius(45),
                zero_high: celsius(53),
            },
            charge_temperatures: TemperatureRange {
                zero_low: celsius(2),
                full_from: celsius(12),
                full_to: celsius(38),
                zero_high: celsius(43),
            },
            lowest_voltage: LOWEST_VOLTAGE.default,
            low_voltage: LOW_VOLTAGE.default,
            highest_voltage: HIGHEST_VOLTAGE.default,
            high_voltage: HIGH_VOLTAGE.default,
            resistance: ResistanceTable::default(),
        }
    }
}

/// Where a reported limit goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    limit: Milliamperes,
    /// A lower limit is taken at once. Otherwise it falls at [`FALL_RATE`].
    at_once: bool,
}

impl Target {
    const fn zero(at_once: bool) -> Self {
        Self {
            limit: Milliamperes::ZERO,
            at_once,
        }
    }
}

/// The two currents that a pack can take, without a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Targets {
    discharge: Target,
    charge: Target,
}

impl Targets {
    /// The current that brings a cell from `voltage` to `limit`, on top of
    /// the one that flows. Negative when the cell has passed the limit.
    /// `room` is the voltage that is left, and `passed` the one on the other
    /// side.
    fn change(room: Millivolts, passed: Millivolts, resistance: Microohms) -> Milliamperes {
        room / resistance - passed / resistance
    }

    /// The voltage limits from one board.
    fn from_cells(
        sample: CellSample,
        resistance: Microohms,
        config: &LimitConfig,
    ) -> [Milliamperes; 2] {
        let lowest = Millivolts::from(sample.lowest);
        let highest = Millivolts::from(sample.highest);
        let (low, high) = (config.lowest_voltage, config.highest_voltage);

        [
            Self::change(lowest - low, low - lowest, resistance) + sample.current,
            Self::change(high - highest, highest - high, resistance) - sample.current,
        ]
    }

    fn new(sample: &PackSample, config: &LimitConfig) -> Self {
        let resistance = config.resistance.at(sample.coldest);
        let maximum = |maximum: Milliamperes, range: &TemperatureRange| {
            maximum * range.fraction(sample.coldest, sample.warmest)
        };
        let charge_maximum = maximum(config.charge_maximum, &config.charge_temperatures);
        let mut limits = [
            maximum(config.discharge_maximum, &config.discharge_temperatures),
            charge_maximum,
        ];
        for board in sample.boards {
            let cells = Self::from_cells(board, resistance, config);
            for (limit, cells) in limits.iter_mut().zip(cells) {
                *limit = (*limit).min(cells);
            }
        }
        let [discharge, charge] = limits.map(|limit| limit.max(Milliamperes::ZERO));
        let any = |outside: fn(&CellSample, &LimitConfig) -> bool| {
            sample.boards.iter().any(|board| outside(board, config))
        };

        Self {
            discharge: Target {
                limit: discharge,
                at_once: any(|board, config| Millivolts::from(board.lowest) < config.low_voltage),
            },
            charge: Target {
                limit: charge,
                at_once: charge_maximum == Milliamperes::ZERO
                    || any(|board, config| Millivolts::from(board.highest) > config.high_voltage),
            },
        }
    }
}

/// One reported limit, which moves towards the calculated one.
#[derive(Debug, Clone, Copy)]
struct Limit(Milliamperes);

impl Limit {
    fn follow(&mut self, target: Target, elapsed: Duration) {
        let change = |rate: u32| {
            let change = rate.saturating_mul(elapsed.as_millis());
            Milliamperes::new(i32::try_from(change).unwrap_or(i32::MAX))
        };
        let lowest = if target.at_once {
            Milliamperes::ZERO
        } else {
            self.0 - change(FALL_RATE)
        };
        self.0 = target.limit.max(lowest).min(self.0 + change(RISE_RATE));
    }
}

/// The limits that the BMS reports. Zero from the start.
#[derive(Debug, Clone)]
pub struct CurrentLimits {
    last: Instant,
    discharge: Limit,
    charge: Limit,
}

impl CurrentLimits {
    pub const fn new(now: Instant) -> Self {
        Self {
            last: now,
            discharge: Limit(Milliamperes::ZERO),
            charge: Limit(Milliamperes::ZERO),
        }
    }

    /// The current that the pack can give, without a direction.
    pub const fn discharge(&self) -> Milliamperes {
        self.discharge.0
    }

    /// The current that the pack can take in, without a direction.
    pub const fn charge(&self) -> Milliamperes {
        self.charge.0
    }

    /// Runs one step at `now`. The sample is [`Measured::Invalid`] also when
    /// the pack may not be used.
    pub fn step(&mut self, now: Instant, sample: Measured<PackSample>, config: &LimitConfig) {
        let targets = match sample {
            Measured::Valid(sample) => Targets::new(&sample, config),
            Measured::Stale(_) => Targets {
                discharge: Target::zero(false),
                charge: Target::zero(false),
            },
            Measured::Invalid => Targets {
                discharge: Target::zero(true),
                charge: Target::zero(true),
            },
        };
        let elapsed = now - self.last;
        self.last = now;
        self.discharge.follow(targets.discharge, elapsed);
        self.charge.follow(targets.charge, elapsed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::BOARDS;
    use aphid_can::CellVoltage;

    const fn amperes(amperes: i32) -> Milliamperes {
        Milliamperes::new(amperes * 1_000)
    }

    fn cells(lowest: u16, highest: u16, current: i32) -> CellSample {
        CellSample {
            lowest: CellVoltage::from_millivolts(lowest).unwrap(),
            highest: CellVoltage::from_millivolts(highest).unwrap(),
            current: amperes(current),
        }
    }

    /// A pack at 25 °C, where the resistance is 1 mΩ.
    fn pack(lowest: u16, highest: u16, current: i32) -> PackSample {
        PackSample {
            boards: [cells(lowest, highest, current); BOARDS],
            coldest: celsius(25),
            warmest: celsius(25),
        }
    }

    fn at(coldest: i8, warmest: i8) -> PackSample {
        PackSample {
            coldest: celsius(coldest),
            warmest: celsius(warmest),
            ..pack(3_700, 3_700, 0)
        }
    }

    /// The calculated discharge and charge limit in A.
    fn calculated(sample: &PackSample) -> (i32, i32) {
        let targets = Targets::new(sample, &LimitConfig::default());
        let amperes = |target: Target| target.limit.get() / 1_000;
        (amperes(targets.discharge), amperes(targets.charge))
    }

    /// Limits that have been reported for a long time, and their next value
    /// after `millis`, in A.
    struct Bench {
        now: Instant,
        limits: CurrentLimits,
    }

    impl Bench {
        fn settled(sample: PackSample) -> Self {
            let mut bench = Self {
                now: Instant::ZERO,
                limits: CurrentLimits::new(Instant::ZERO),
            };
            bench.after(10_000, Measured::Valid(sample));
            bench
        }

        fn after(&mut self, millis: u32, sample: Measured<PackSample>) -> (i32, i32) {
            for _ in 0..millis / 10 {
                self.now = self.now + Duration::from_millis(10);
                self.limits.step(self.now, sample, &LimitConfig::default());
            }
            let amperes = |limit: Milliamperes| limit.get() / 1_000;
            (
                amperes(self.limits.discharge()),
                amperes(self.limits.charge()),
            )
        }
    }

    #[test]
    fn the_fixed_maximum_is_the_limit_of_a_pack_in_the_middle() {
        assert_eq!(calculated(&pack(3_700, 3_700, 0)), (250, 100));
    }

    /// The example on the `bms` wiki page, and the same for charging.
    #[test]
    fn the_voltage_limit_adds_what_the_cells_have_left() {
        assert_eq!(calculated(&pack(3_300, 3_700, 100)).0, 200);
        assert_eq!(calculated(&pack(3_700, 4_050, -30)).1, 80);
    }

    #[test]
    fn at_the_voltage_limit_the_limit_is_the_current_that_flows() {
        for (sample, expected) in [
            (pack(3_200, 3_300, 60), 60),
            (pack(3_200, 3_300, 0), 0),
            // Below the voltage, and with a current the other way.
            (pack(3_190, 3_300, 60), 50),
            (pack(3_140, 3_300, 60), 0),
            (pack(3_200, 3_300, -40), 0),
        ] {
            assert_eq!(calculated(&sample).0, expected, "{sample:?}");
        }
        for (sample, expected) in [
            (pack(4_000, 4_100, -40), 40),
            (pack(4_000, 4_100, 0), 0),
            (pack(4_000, 4_110, -40), 30),
            (pack(4_000, 4_140, -40), 0),
            (pack(4_000, 4_100, 40), 0),
        ] {
            assert_eq!(calculated(&sample).1, expected, "{sample:?}");
        }
    }

    /// The boards can be from different moments, so the lowest cell does not
    /// have to give the lowest limit.
    #[test]
    fn each_board_uses_its_own_current() {
        let mut sample = pack(3_700, 3_700, 0);
        sample.boards[2] = cells(3_250, 3_300, 100);
        sample.boards[5] = cells(3_300, 3_350, 10);

        assert_eq!(calculated(&sample).0, 110);
    }

    #[test]
    fn extreme_values_stay_within_the_maximum() {
        let extreme = |current| CellSample {
            lowest: CellVoltage::default(),
            highest: CellVoltage::MAX,
            current: Milliamperes::new(current),
        };
        for current in [i32::MIN, 0, i32::MAX] {
            let sample = PackSample {
                boards: [extreme(current); BOARDS],
                ..pack(0, 0, 0)
            };
            let (discharge, charge) = calculated(&sample);
            assert!((0..=250).contains(&discharge), "{discharge}");
            assert!((0..=100).contains(&charge), "{charge}");
        }
    }

    #[test]
    fn the_maximum_falls_in_a_straight_line_with_the_temperature() {
        for (degrees, discharge) in [
            (-19, 0),
            (-18, 0),
            (-9, 125),
            (0, 250),
            (45, 250),
            (49, 125),
            (53, 0),
            (54, 0),
        ] {
            let limit = calculated(&at(degrees, degrees)).0;
            // The voltage limit of a cold pack is lower than this maximum.
            let resistance = ResistanceTable::default().at(celsius(degrees)).get();
            let voltage = 500_000 / resistance as i32;
            assert_eq!(limit, discharge.min(voltage), "{degrees} °C");
        }
        for (degrees, charge) in [(2, 0), (7, 50), (12, 100), (38, 100), (40, 60), (43, 0)] {
            assert_eq!(calculated(&at(degrees, degrees)).1, charge, "{degrees} °C");
        }
        // The coldest and the warmest sensor both count.
        assert_eq!(calculated(&at(7, 25)).1, 50);
        assert_eq!(calculated(&at(25, 40)).1, 60);
        assert_eq!(calculated(&at(7, 42)).1, 20);
    }

    #[test]
    fn the_resistance_follows_the_table() {
        let table = ResistanceTable::default();
        for (degrees, expected) in [
            (-40, 4_000),
            (-10, 4_000),
            (-5, 3_500),
            (0, 3_000),
            (4, 2_600),
            (10, 2_000),
            (22, 1_200),
            (25, 1_000),
            (39, 1_000),
            (40, 1_000),
            (90, 1_000),
        ] {
            assert_eq!(table.at(celsius(degrees)).get(), expected, "{degrees} °C");
        }
        let rising = ResistanceTable([1, 2, 3, 4, 6].map(|r| Microohms::new(r * 1_000)));
        assert_eq!(rising.at(celsius(40)).get(), 6_000);
        assert_eq!(rising.at(celsius(41)).get(), 6_000);
    }

    #[test]
    fn a_limit_rises_at_50_and_falls_at_500_amperes_per_second() {
        let full = Measured::Valid(pack(3_700, 3_700, 0));
        let mut bench = Bench {
            now: Instant::ZERO,
            limits: CurrentLimits::new(Instant::ZERO),
        };
        assert_eq!(bench.after(100, full), (5, 5));
        assert_eq!(bench.after(900, full), (50, 50));
        assert_eq!(bench.after(4_000, full), (250, 100));

        // At 3.20 V and 4.10 V without a current both are zero.
        let empty = Measured::Valid(pack(3_200, 4_100, 0));
        assert_eq!(bench.after(100, empty), (200, 50));
        assert_eq!(bench.after(400, empty), (0, 0));
    }

    /// Each row of the table under "Changes of the limits" that depends on a
    /// measurement. The BMS that is blocked or tripped is in the tests of
    /// the controller.
    #[test]
    fn a_limit_takes_the_lower_value_at_once() {
        let full = pack(3_700, 3_700, 0);
        for (sample, expected) in [
            // The lowest cell at and below 3.10 V.
            (Measured::Valid(pack(3_100, 3_700, 150)), (245, 100)),
            (Measured::Valid(pack(3_099, 3_700, 150)), (49, 100)),
            // The highest cell at and above 4.13 V.
            (Measured::Valid(pack(3_700, 4_130, -80)), (250, 95)),
            (Measured::Valid(pack(3_700, 4_131, -80)), (250, 49)),
            // Too cold and too warm to charge, and just not.
            (Measured::Valid(at(3, 20)), (245, 95)),
            (Measured::Valid(at(2, 20)), (245, 0)),
            (Measured::Valid(at(20, 43)), (250, 0)),
            (Measured::Stale(full), (245, 95)),
            (Measured::Invalid, (0, 0)),
        ] {
            assert_eq!(
                Bench::settled(full).after(10, sample),
                expected,
                "{sample:?}"
            );
        }
    }

    #[test]
    fn it_rises_slowly_after_a_fall_at_once() {
        let full = pack(3_700, 3_700, 0);
        let mut bench = Bench::settled(full);
        bench.after(10, Measured::Invalid);

        assert_eq!(bench.after(100, Measured::Valid(full)), (5, 5));
    }

    /// Half of the power is left when the BMS makes the open request.
    #[test]
    fn stale_measurements_halve_the_limit_in_a_quarter_of_a_second() {
        let full = pack(3_700, 3_700, 0);
        let mut bench = Bench::settled(full);

        assert_eq!(bench.after(250, Measured::Stale(full)), (125, 0));
    }

    #[test]
    fn a_late_step_moves_the_limit_as_far() {
        let mut limits = CurrentLimits::new(Instant::from_millis(u32::MAX));
        let full = Measured::Valid(pack(3_700, 3_700, 0));
        let config = LimitConfig::default();
        limits.step(Instant::from_millis(99), full, &config);
        assert_eq!(limits.discharge(), amperes(5));
        // The time saturates as well.
        limits.step(Instant::from_millis(98), full, &config);
        assert_eq!(limits.discharge(), amperes(250));
    }

    #[test]
    fn the_default_parameters_pass_their_check() {
        let protection = ProtectionConfig::default();
        assert_eq!(LimitConfig::default().check(&protection), Ok(()));
    }

    #[test]
    fn parameters_outside_the_open_requests_are_refused() {
        type Change = fn(&mut LimitConfig);
        let protection = ProtectionConfig::default();
        let refused: [Change; 14] = [
            |config| config.discharge_maximum = amperes(251),
            |config| config.discharge_maximum = amperes(-1),
            |config| config.charge_maximum = amperes(101),
            |config| config.low_voltage = Millivolts::new(2_999),
            |config| config.low_voltage = Millivolts::new(3_201),
            |config| config.lowest_voltage = Millivolts::new(3_501),
            |config| config.high_voltage = Millivolts::new(4_151),
            |config| config.high_voltage = Millivolts::new(4_099),
            |config| config.highest_voltage = Millivolts::new(3_799),
            |config| config.discharge_temperatures.zero_low = celsius(-21),
            |config| config.charge_temperatures.zero_high = celsius(46),
            |config| config.charge_temperatures.full_from = celsius(2),
            |config| config.charge_temperatures.full_to = celsius(11),
            |config| config.resistance.0[2] = Microohms::new(499),
        ];
        for (index, change) in refused.into_iter().enumerate() {
            let mut config = LimitConfig::default();
            change(&mut config);
            assert!(config.check(&protection).is_err(), "{index}");
        }

        let accepted: [Change; 4] = [
            |config| config.low_voltage = Millivolts::new(3_000),
            |config| config.high_voltage = Millivolts::new(4_150),
            |config| config.discharge_maximum = amperes(0),
            |config| config.resistance.0 = [Microohms::new(20_000); 5],
        ];
        for (index, change) in accepted.into_iter().enumerate() {
            let mut config = LimitConfig::default();
            change(&mut config);
            assert_eq!(config.check(&protection), Ok(()), "{index}");
        }
    }
}
