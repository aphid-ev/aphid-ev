//! The state of charge of every cell, with a Kalman filter for each.
//!
//! Nothing that protects the cells uses the result. Only this estimate uses
//! floating point, and only with `+`, `-`, `*` and `/`, so the host and the
//! MCU calculate the same bits. The `bms` wiki page has the equations
//! under "State of charge".

use aphid_can::{CellVoltage, StateOfCharge};
use ecu_core::{Bounds, Duration, Fraction, Instant, Milliamperes, Millivolts, OutOfBounds};

use crate::balancing::DUTY;
use crate::charge::ChargeCounter;
use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, PerCell};
use crate::limits::Microohms;
use crate::measurements::Measurements;

/// How often the filter runs. An `f32` cannot hold the small changes of a
/// much shorter step.
pub const PERIOD: Duration = Duration::from_secs(1);

/// The variance of a state of charge that comes from the voltage alone,
/// which is 10 % squared.
const UNKNOWN_VARIANCE: f32 = 0.01;
/// The smallest variance at the start, 3 % squared. The variance of the
/// filter does not include the errors of its model.
const START_VARIANCE: f32 = 0.0009;
/// The voltage error of a cell that has rested, as a variance: 15 mV squared.
const REST_VARIANCE: f32 = 0.000_225;

pub const CAPACITY: Bounds<AmpereSeconds> = Bounds {
    name: "capacity of a cell pair",
    min: AmpereSeconds::from_ampere_hours(80),
    max: AmpereSeconds::from_ampere_hours(150),
    default: AmpereSeconds::from_ampere_hours(130),
};
/// The part of the resistance of a cell pair that acts at once.
pub const FAST_RESISTANCE: Bounds<Microohms> = Bounds {
    name: "fast part of the cell resistance",
    min: Microohms::new(0),
    max: Microohms::new(5_000),
    default: Microohms::new(600),
};
/// The part that builds up and fades.
pub const SLOW_RESISTANCE: Bounds<Microohms> = Bounds {
    name: "slow part of the cell resistance",
    default: Microohms::new(300),
    ..FAST_RESISTANCE
};
pub const SLOW_TIME: Bounds<Duration> = Bounds {
    name: "time constant of the slow part of the cell resistance",
    min: Duration::from_secs(10),
    max: Duration::from_secs(600),
    default: Duration::from_secs(60),
};
/// The errors are standard deviations.
pub const VOLTAGE_ERROR: Bounds<Millivolts> = Bounds {
    name: "voltage error of the filter",
    min: Millivolts::new(50),
    max: Millivolts::new(1_000),
    default: Millivolts::new(250),
};
pub const RESISTANCE_ERROR: Bounds<Microohms> = Bounds {
    name: "resistance error of the filter",
    min: Microohms::new(0),
    max: Microohms::new(20_000),
    default: Microohms::new(4_000),
};
pub const CURRENT_ERROR: Bounds<Milliamperes> = Bounds {
    name: "current error of the filter",
    min: Milliamperes::new(0),
    max: Milliamperes::new(5_000),
    default: Milliamperes::new(500),
};
pub const CURRENT_ERROR_TIME: Bounds<Duration> = Bounds {
    name: "duration of a current error",
    min: Duration::from_secs(1),
    max: Duration::from_secs(600),
    default: Duration::from_secs(60),
};
/// The resting voltages that are reported as 0 % and 100 %.
pub const EMPTY_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "cell voltage for 0 %",
    min: Millivolts::new(3_000),
    max: Millivolts::new(3_600),
    default: Millivolts::new(3_400),
};
pub const FULL_VOLTAGE: Bounds<Millivolts> = Bounds {
    name: "cell voltage for 100 %",
    min: Millivolts::new(3_900),
    max: Millivolts::new(4_200),
    default: Millivolts::new(4_100),
};

/// The resistor that discharges a cell while it is balanced.
pub const BALANCING_RESISTANCE: Bounds<Microohms> = Bounds {
    name: "balancing resistor",
    min: Microohms::new(20_000_000),
    max: Microohms::new(200_000_000),
    default: Microohms::new(39_000_000),
};

/// A charge in A·s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AmpereSeconds(u32);

impl AmpereSeconds {
    pub const fn new(ampere_seconds: u32) -> Self {
        Self(ampere_seconds)
    }

    pub const fn from_ampere_hours(ampere_hours: u16) -> Self {
        Self(ampere_hours as u32 * 3_600)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

/// The parameters of the filter. They are whole numbers, as every parameter
/// of an ECU is.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChargeConfig {
    pub capacity: AmpereSeconds,
    pub fast_resistance: Microohms,
    pub slow_resistance: Microohms,
    pub slow_time: Duration,
    /// `s_V` and `r_N` on the wiki page.
    pub voltage_error: Millivolts,
    pub resistance_error: Microohms,
    /// `s_I` and `t_I` on the wiki page.
    pub current_error: Milliamperes,
    pub current_error_time: Duration,
    pub empty_voltage: Millivolts,
    pub full_voltage: Millivolts,
    pub balancing_resistance: Microohms,
}

impl ChargeConfig {
    /// Checks every parameter against its bounds.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        CAPACITY.check(self.capacity)?;
        FAST_RESISTANCE.check(self.fast_resistance)?;
        SLOW_RESISTANCE.check(self.slow_resistance)?;
        SLOW_TIME.check(self.slow_time)?;
        VOLTAGE_ERROR.check(self.voltage_error)?;
        RESISTANCE_ERROR.check(self.resistance_error)?;
        CURRENT_ERROR.check(self.current_error)?;
        CURRENT_ERROR_TIME.check(self.current_error_time)?;
        EMPTY_VOLTAGE.check(self.empty_voltage)?;
        FULL_VOLTAGE.check(self.full_voltage)?;
        BALANCING_RESISTANCE.check(self.balancing_resistance)?;
        Ok(())
    }

    /// What a step of `elapsed` seconds adds to the variance of the charge,
    /// `Q` on the wiki page.
    fn charge_variance(&self, elapsed: f32) -> f32 {
        let error = self.current_error.as_amperes() / self.capacity.get() as f32;
        error * error * self.current_error_time.as_secs_f32() * elapsed
    }

    /// The variance of the voltage error, `N` on the wiki page.
    fn voltage_variance(&self, current: MeanCurrent) -> f32 {
        let fixed = self.voltage_error.as_volts();
        let resistance = self.resistance_error.as_ohms();
        fixed * fixed + resistance * resistance * current.square
    }
}

/// The start values of the wiki page. None of them has been measured.
impl Default for ChargeConfig {
    fn default() -> Self {
        Self {
            capacity: CAPACITY.default,
            fast_resistance: FAST_RESISTANCE.default,
            slow_resistance: SLOW_RESISTANCE.default,
            slow_time: SLOW_TIME.default,
            voltage_error: VOLTAGE_ERROR.default,
            resistance_error: RESISTANCE_ERROR.default,
            current_error: CURRENT_ERROR.default,
            current_error_time: CURRENT_ERROR_TIME.default,
            empty_voltage: EMPTY_VOLTAGE.default,
            full_voltage: FULL_VOLTAGE.default,
            balancing_resistance: BALANCING_RESISTANCE.default,
        }
    }
}

/// The open-circuit voltage of a cell in mV, at every 5 % of its charge.
struct OpenCircuitVoltage([u16; 21]);

/// Approximate values for a typical NMC cell, rounded to 10 mV. A
/// measurement of a Zoe module replaces them.
const OPEN_CIRCUIT: OpenCircuitVoltage = OpenCircuitVoltage([
    3_000, 3_400, 3_480, 3_540, 3_580, 3_600, 3_620, 3_640, 3_660, 3_680, 3_710, 3_750, 3_790,
    3_840, 3_890, 3_940, 4_000, 4_050, 4_100, 4_150, 4_200,
]);
// The filter divides by the slope, and a voltage must have one charge.
const _: () = assert!(OpenCircuitVoltage::rises(&OPEN_CIRCUIT.0));

/// The straight line between two entries of the table.
#[derive(Debug, Clone, Copy)]
struct Segment {
    /// The charge and the voltage at its lower end.
    charge: f32,
    voltage: f32,
    /// In V for the whole range of the charge.
    slope: f32,
}

impl OpenCircuitVoltage {
    const fn rises(table: &[u16]) -> bool {
        match table {
            [low, rest @ ..] => match rest {
                [high, ..] => *low < *high && Self::rises(rest),
                [] => true,
            },
            [] => true,
        }
    }

    /// The last segment that `starts` at or below what is looked for. The
    /// first one for anything below the table.
    fn segment(&self, starts: impl Fn(&Segment) -> bool) -> Segment {
        let step = 1.0 / (self.0.len() - 1) as f32;
        let mut found = None;
        for (index, (low, high)) in self.0.iter().zip(self.0.iter().skip(1)).enumerate() {
            let segment = Segment {
                charge: index as f32 * step,
                voltage: f32::from(*low) / 1_000.0,
                slope: f32::from(high - low) / 1_000.0 / step,
            };
            if found.is_none() || starts(&segment) {
                found = Some(segment);
            }
        }
        // The table is never empty.
        found.unwrap_or(Segment {
            charge: 0.0,
            voltage: 0.0,
            slope: 1.0,
        })
    }

    /// The voltage at `charge` and the slope there.
    fn at(&self, charge: f32) -> (f32, f32) {
        let segment = self.segment(|segment| segment.charge <= charge);
        let voltage = segment.voltage + (charge - segment.charge) * segment.slope;
        (voltage, segment.slope)
    }

    /// The charge of a rested cell with this voltage, from 0 to 1.
    fn charge_at(&self, voltage: f32) -> f32 {
        let segment = self.segment(|segment| segment.voltage <= voltage);
        (segment.charge + (voltage - segment.voltage) / segment.slope).clamp(0.0, 1.0)
    }
}

/// The estimate of one cell pair.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CellEstimate {
    /// From 0 to 1, `x` on the wiki page.
    charge: f32,
    /// `P` on the wiki page.
    variance: f32,
}

impl CellEstimate {
    /// `None` for a charge outside 0 to 1, for a variance outside 0 to 1, and
    /// for a value that is not a number.
    pub fn new(charge: f32, variance: f32) -> Option<Self> {
        let valid = |value: f32| (0.0..=1.0).contains(&value);
        (valid(charge) && valid(variance)).then_some(Self { charge, variance })
    }

    /// The state of charge, from 0 to 1 of the capacity.
    pub const fn charge(self) -> f32 {
        self.charge
    }

    pub const fn variance(self) -> f32 {
        self.variance
    }

    /// Takes the part of the capacity that has left the cell, and what that
    /// adds to the variance.
    fn predict(&mut self, lost: f32, variance: f32) {
        self.charge = (self.charge - lost).clamp(0.0, 1.0);
        self.variance = (self.variance + variance).min(1.0);
    }

    /// Takes a `voltage` without the drop over the resistances, and the
    /// variance of its error.
    fn correct(&mut self, voltage: f32, variance: f32) {
        let (expected, slope) = OPEN_CIRCUIT.at(self.charge);
        let gain = self.variance * slope / (slope * slope * self.variance + variance);
        self.charge = (self.charge + gain * (voltage - expected)).clamp(0.0, 1.0);
        self.variance *= 1.0 - gain * slope;
    }
}

/// The string current of a step of the filter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MeanCurrent {
    /// In A, positive out of the battery.
    pub mean: f32,
    /// The mean of its square in A². A second with 100 A out and 100 A in has
    /// a mean of zero, and its voltages are still uncertain.
    pub square: f32,
}

/// What the filter takes in one step.
#[derive(Debug, Clone, PartialEq)]
pub struct ChargeStep {
    pub elapsed: Duration,
    /// Out of the battery, in A·s.
    pub charge: f32,
    /// `None` when it was not measured. The voltages are then not used.
    pub current: Option<MeanCurrent>,
    /// The mean voltages of the cells on each board in V. `None` without a
    /// reading.
    pub voltages: [Option<[f32; CELLS_PER_BOARD]>; BOARDS],
    /// The charge that each cell lost through its own balancing resistor, in
    /// A·s. The shunt does not see it.
    pub balancing: PerCell<f32>,
}

/// The estimate of every cell in a pack, which the BMS keeps in the FRAM.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChargeEstimate {
    cells: PerCell<CellEstimate>,
    /// The voltage over the slow part of the resistance in V, the same for
    /// all cells. `V_slow` on the wiki page.
    slow: f32,
}

impl ChargeEstimate {
    /// `None` for a slow voltage that no current can give.
    pub fn new(cells: PerCell<CellEstimate>, slow: f32) -> Option<Self> {
        (-10.0..=10.0)
            .contains(&slow)
            .then_some(Self { cells, slow })
    }

    /// The estimate at the start, from the voltages of the cells without a
    /// current. The BMS does not know how long the cells have rested since
    /// the estimate was `stored`. It takes the middle between not at all and
    /// long enough.
    pub fn start(stored: Option<Self>, voltages: &PerCell<CellVoltage>) -> Self {
        let mut estimate = stored.unwrap_or(Self {
            cells: voltages.map(|board| {
                board.map(|voltage| CellEstimate {
                    charge: OPEN_CIRCUIT.charge_at(Millivolts::from(voltage).as_volts()),
                    variance: UNKNOWN_VARIANCE,
                })
            }),
            slow: 0.0,
        });
        if stored.is_none() {
            return estimate;
        }

        estimate.slow /= 2.0;
        let variance = REST_VARIANCE + estimate.slow * estimate.slow;
        let cells = estimate.cells.iter_mut().flatten();
        for (cell, voltage) in cells.zip(voltages.iter().flatten()) {
            cell.variance = cell.variance.max(START_VARIANCE);
            cell.correct(
                Millivolts::from(*voltage).as_volts() + estimate.slow,
                variance,
            );
        }
        estimate
    }

    /// Runs one step of the filter.
    pub fn step(&mut self, step: &ChargeStep, config: &ChargeConfig) {
        let elapsed = step.elapsed.as_secs_f32();
        let capacity = config.capacity.get() as f32;
        let variance = config.charge_variance(elapsed);
        let cells = self.cells.iter_mut().flatten();
        for (cell, balancing) in cells.zip(step.balancing.iter().flatten()) {
            cell.predict((step.charge + balancing) / capacity, variance);
        }

        let Some(current) = step.current else {
            return;
        };
        let settled = current.mean * config.slow_resistance.as_ohms();
        self.slow += (settled - self.slow) * elapsed / (config.slow_time.as_secs_f32() + elapsed);
        let drop = current.mean * config.fast_resistance.as_ohms() + self.slow;
        let variance = config.voltage_variance(current);
        for (cells, voltages) in self.cells.iter_mut().zip(&step.voltages) {
            let Some(voltages) = voltages else {
                continue;
            };
            for (cell, voltage) in cells.iter_mut().zip(voltages) {
                cell.correct(voltage + drop, variance);
            }
        }
    }

    /// The board at the pack negative is first, and so is its lowest cell.
    pub const fn cells(&self) -> &PerCell<CellEstimate> {
        &self.cells
    }

    /// `V_slow` on the wiki page.
    pub const fn slow_voltage(&self) -> f32 {
        self.slow
    }

    /// The cell with the lowest state of charge.
    pub fn lowest(&self) -> CellEstimate {
        let [[first, ..], ..] = self.cells;
        self.cells
            .iter()
            .flatten()
            .fold(first, |lowest, cell| match cell.charge < lowest.charge {
                true => *cell,
                false => lowest,
            })
    }

    /// The state of charge of the pack, which is that of the lowest cell
    /// between the voltages for 0 % and 100 %.
    pub fn reported(&self, config: &ChargeConfig) -> StateOfCharge {
        let [empty, full] = [config.empty_voltage, config.full_voltage]
            .map(|voltage| OPEN_CIRCUIT.charge_at(voltage.as_volts()));
        let part = (self.lowest().charge - empty) / (full - empty);
        let one = f32::from(Fraction::ONE.as_hundredths_of_percent());
        let hundredths = part.clamp(0.0, 1.0) * one + 0.5;
        Fraction::from_hundredths_of_percent(hundredths as u16).into()
    }
}

/// Adds up values for their mean.
#[derive(Debug, Clone, Copy)]
struct Sum<const COUNT: usize> {
    sums: [f32; COUNT],
    count: u16,
}

impl<const COUNT: usize> Sum<COUNT> {
    const EMPTY: Self = Self {
        sums: [0.0; COUNT],
        count: 0,
    };

    fn add(&mut self, values: [f32; COUNT]) {
        for (sum, value) in self.sums.iter_mut().zip(values) {
            *sum += value;
        }
        self.count = self.count.saturating_add(1);
    }

    fn mean(&self) -> Option<[f32; COUNT]> {
        (self.count > 0).then(|| self.sums.map(|sum| sum / f32::from(self.count)))
    }
}

/// Collects the measurements of each second, and runs the filter with them.
#[derive(Debug, Clone)]
pub struct ChargeEstimator {
    stored: Option<ChargeEstimate>,
    /// `None` until every cell has been read once.
    estimate: Option<ChargeEstimate>,
    /// When the present second began, and the charge counter then.
    since: Instant,
    counted: ChargeCounter,
    /// The current and its square.
    current: Sum<2>,
    voltages: [Sum<CELLS_PER_BOARD>; BOARDS],
    /// One for each step in which the cell was discharged, and zero for the
    /// others. The mean is the part of the second.
    balancing: [Sum<CELLS_PER_BOARD>; BOARDS],
}

impl ChargeEstimator {
    /// `stored` is the last estimate before the sleep or the loss of power.
    pub const fn new(now: Instant, stored: Option<ChargeEstimate>) -> Self {
        Self {
            stored,
            estimate: None,
            since: now,
            counted: ChargeCounter::new(),
            current: Sum::EMPTY,
            voltages: [Sum::EMPTY; BOARDS],
            balancing: [Sum::EMPTY; BOARDS],
        }
    }

    pub const fn estimate(&self) -> Option<&ChargeEstimate> {
        self.estimate.as_ref()
    }

    /// Takes which `cells` were discharged since the last step. Call it before
    /// [`ChargeEstimator::step`].
    pub fn add_balancing(&mut self, cells: &PerCell<bool>) {
        for (sum, cells) in self.balancing.iter_mut().zip(cells) {
            sum.add(cells.map(|on| f32::from(u8::from(on))));
        }
    }

    /// The charge that each cell lost through its resistor in the `elapsed`
    /// time, with its mean voltage. A board without a reading in a whole
    /// second is stale, and then nothing is balanced.
    fn balancing(
        &self,
        elapsed: Duration,
        voltages: &[Option<[f32; CELLS_PER_BOARD]>; BOARDS],
        config: &ChargeConfig,
    ) -> PerCell<f32> {
        let scale = DUTY * elapsed.as_secs_f32() / config.balancing_resistance.as_ohms();
        let mut lost = PerCell::default();
        for ((lost, sum), voltages) in lost.iter_mut().zip(&self.balancing).zip(voltages) {
            let (Some(part), Some(voltages)) = (sum.mean(), voltages) else {
                continue;
            };
            for ((lost, part), voltage) in lost.iter_mut().zip(part).zip(voltages) {
                *lost = part * voltage * scale;
            }
        }
        lost
    }

    /// Takes what the BMS measured since the last call: the mean `current`,
    /// the charge counter and what the cell boards have sent.
    pub fn step(
        &mut self,
        now: Instant,
        current: Option<Milliamperes>,
        counter: ChargeCounter,
        readings: &[BoardReading; BOARDS],
        measurements: &Measurements,
        config: &ChargeConfig,
    ) {
        if self.estimate.is_none() {
            // The BMS is blocked until it has read every cell, so no current
            // flows yet.
            self.estimate = measurements
                .every_cell(now)
                .map(|cells| ChargeEstimate::start(self.stored, &cells));
            self.begin(now, counter);
            return;
        }

        if let Some(current) = current.map(Milliamperes::as_amperes) {
            self.current.add([current, current * current]);
        }
        for (sum, reading) in self.voltages.iter_mut().zip(readings) {
            if let Some(cells) = reading.cells {
                sum.add(
                    cells
                        .voltages
                        .map(|voltage| Millivolts::from(voltage).as_volts()),
                );
            }
        }
        let elapsed = now - self.since;
        if elapsed < PERIOD {
            return;
        }

        let voltages = self.voltages.map(|sum| sum.mean());
        let step = ChargeStep {
            elapsed,
            charge: counter.ampere_seconds_since(self.counted),
            current: self
                .current
                .mean()
                .map(|[mean, square]| MeanCurrent { mean, square }),
            voltages,
            balancing: self.balancing(elapsed, &voltages, config),
        };
        if let Some(estimate) = &mut self.estimate {
            estimate.step(&step, config);
        }
        self.begin(now, counter);
    }

    /// Begins the next second.
    fn begin(&mut self, now: Instant, counter: ChargeCounter) {
        self.since = now;
        self.counted = counter;
        self.current = Sum::EMPTY;
        self.voltages = [Sum::EMPTY; BOARDS];
        self.balancing = [Sum::EMPTY; BOARDS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::CellReading;

    const CONFIG: fn() -> ChargeConfig = ChargeConfig::default;

    fn cells<T: Copy>(value: T) -> PerCell<T> {
        [[value; CELLS_PER_BOARD]; BOARDS]
    }

    fn estimate(charge: f32, variance: f32, slow: f32) -> ChargeEstimate {
        let cell = CellEstimate::new(charge, variance).unwrap();
        ChargeEstimate::new(cells(cell), slow).unwrap()
    }

    fn millivolts(voltage: f32) -> CellVoltage {
        CellVoltage::from_millivolts((voltage * 1_000.0).round() as u16).unwrap()
    }

    /// One second of a constant `current` in A at `voltage`.
    fn second(current: f32, voltage: f32) -> ChargeStep {
        ChargeStep {
            elapsed: PERIOD,
            charge: current,
            current: Some(MeanCurrent {
                mean: current,
                square: current * current,
            }),
            voltages: [Some([voltage; CELLS_PER_BOARD]); BOARDS],
            balancing: cells(0.0),
        }
    }

    #[track_caller]
    fn assert_near(value: f32, expected: f32, tolerance: f32) {
        assert!((value - expected).abs() <= tolerance, "{value}, {expected}");
    }

    #[test]
    fn the_table_has_one_charge_for_every_voltage() {
        assert!(!OpenCircuitVoltage::rises(&[1, 2, 2]));
        for (charge, voltage) in [
            (0.0, 3.0),
            (0.05, 3.4),
            (0.525, 3.73),
            (0.9, 4.1),
            (1.0, 4.2),
        ] {
            assert_near(OPEN_CIRCUIT.at(charge).0, voltage, 1e-5);
            assert_near(OPEN_CIRCUIT.charge_at(voltage), charge, 1e-5);
        }
        assert_near(OPEN_CIRCUIT.at(0.525).1, 0.8, 1e-4);
        assert_eq!(OPEN_CIRCUIT.charge_at(2.0), 0.0);
        assert_eq!(OPEN_CIRCUIT.charge_at(65.0), 1.0);
    }

    /// The figures on the wiki page.
    #[test]
    fn the_variances_come_from_the_parameters() {
        let config = CONFIG();
        assert_near(config.charge_variance(1.0) * 1e11, 6.8, 0.06);
        assert_near(
            config.charge_variance(10.0) / config.charge_variance(1.0),
            10.0,
            1e-4,
        );
        for (rms, expected) in [(0.0, 0.0625), (100.0, 0.2225)] {
            let current = MeanCurrent {
                mean: 0.0,
                square: rms * rms,
            };
            assert_near(config.voltage_variance(current), expected, 1e-6);
        }
    }

    #[test]
    fn the_charge_lowers_every_cell_and_the_balancing_its_own() {
        let mut filter = estimate(0.6, 0.0, 0.0);
        let mut step = second(100.0, 0.0);
        step.voltages = [None; BOARDS];
        step.balancing[2][3] = 468.0;
        filter.step(&step, &CONFIG());

        // 100 A·s of 468 000, and 0.1 % more.
        assert_near(filter.cells[0][0].charge, 0.6 - 100.0 / 468_000.0, 1e-7);
        assert_near(
            filter.cells[2][3].charge,
            0.6 - 100.0 / 468_000.0 - 0.001,
            1e-7,
        );
        assert_eq!(filter.lowest(), filter.cells[2][3]);
    }

    /// With numbers that are calculated by hand from the wiki page.
    #[test]
    fn a_voltage_corrects_the_charge_by_the_gain() {
        let mut cell = CellEstimate::new(0.525, 0.01).unwrap();
        // 10 mV above the 3.73 V of the table, whose slope is 0.8 V there.
        cell.correct(3.74, 0.0625);

        let gain = 0.01 * 0.8 / (0.64 * 0.01 + 0.0625);
        assert_near(cell.charge, 0.525 + gain * 0.01, 1e-6);
        assert_near(cell.variance, (1.0 - gain * 0.8) * 0.01, 1e-7);
    }

    #[test]
    fn the_slow_voltage_builds_up_and_fades() {
        let mut filter = estimate(0.5, 0.001, 0.0);
        for _ in 0..60 {
            filter.step(&second(100.0, 3.6), &CONFIG());
        }
        // 100 A over 0.3 mΩ, of which 63 % after one time constant.
        assert_near(filter.slow, 0.019, 0.0005);
        for _ in 0..600 {
            filter.step(&second(0.0, 3.6), &CONFIG());
        }
        assert_near(filter.slow, 0.0, 1e-4);
    }

    /// A cell that has just been driven with 200 A, and one that has rested.
    /// The stored values are the same.
    #[test]
    fn a_start_is_near_for_a_driven_and_a_rested_cell() {
        for percent in 5..=95 {
            let charge = percent as f32 / 100.0;
            let slow = 200.0 * 0.0003;
            let stored = estimate(charge, 1e-6, slow);
            let resting = OPEN_CIRCUIT.at(charge).0;
            for voltage in [resting, resting - slow] {
                let started = ChargeEstimate::start(Some(stored), &cells(millivolts(voltage)));
                assert_near(started.lowest().charge, charge, 0.02);
                assert_near(started.slow, slow / 2.0, 1e-6);
            }
        }
    }

    /// The car was charged or replaced while the board had no supply.
    #[test]
    fn a_start_removes_most_of_a_wrong_stored_charge() {
        for wrong in [0.45, 0.75] {
            let voltage = millivolts(OPEN_CIRCUIT.at(0.6).0);
            let started = ChargeEstimate::start(Some(estimate(wrong, 1e-6, 0.0)), &cells(voltage));
            assert_near(started.lowest().charge, 0.6, 0.05);
        }
    }

    #[test]
    fn a_start_without_stored_values_uses_the_voltage() {
        let mut voltages = cells(millivolts(3.94));
        voltages[4][2] = millivolts(3.68);
        let started = ChargeEstimate::start(None, &voltages);

        assert_near(started.cells[0][0].charge, 0.75, 1e-5);
        assert_near(started.lowest().charge, 0.45, 1e-5);
        assert_eq!(started.lowest().variance, 0.01);
        assert_eq!(started.slow, 0.0);
    }

    #[test]
    fn the_report_is_a_scale_between_two_voltages() {
        let config = CONFIG();
        for (charge, half_percent) in [
            (0.0, 0),
            (0.05, 0),
            // Halfway between 5 % and 90 %.
            (0.475, 100),
            (0.9, 200),
            (1.0, 200),
        ] {
            let reported = estimate(charge, 0.0, 0.0).reported(&config);
            assert_eq!(reported.as_half_percent(), half_percent, "{charge}");
        }
    }

    #[test]
    fn values_that_no_filter_gives_are_refused() {
        for value in [-0.001, 1.001, f32::NAN, f32::INFINITY] {
            assert_eq!(CellEstimate::new(value, 0.1), None);
            assert_eq!(CellEstimate::new(0.1, value), None);
        }
        let cell = CellEstimate::new(0.5, 0.1).unwrap();
        for slow in [f32::NAN, f32::NEG_INFINITY, 11.0] {
            assert_eq!(ChargeEstimate::new(cells(cell), slow), None);
        }
    }

    /// Every combination of the ends of the inputs, many times.
    #[test]
    fn extreme_inputs_give_values_from_0_to_1() {
        let ends = [f32::from(u16::MAX) / 1_000.0, 0.0, 3.7];
        let currents = [-2_147_483.0, 0.0, 2_147_483.0];
        for charge in [0.0, 0.5, 1.0] {
            for voltage in ends {
                for current in currents {
                    for elapsed in [Duration::ZERO, PERIOD, Duration::MAX] {
                        let mut filter = estimate(charge, 1.0, -10.0);
                        let step = ChargeStep {
                            elapsed,
                            ..second(current, voltage)
                        };
                        for _ in 0..100 {
                            filter.step(&step, &CONFIG());
                            let CellEstimate { charge, variance } = filter.lowest();
                            assert!(CellEstimate::new(charge, variance).is_some(), "{filter:?}");
                            assert!(filter.slow.is_finite());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn parameters_outside_their_bounds_are_refused() {
        type Change = fn(&mut ChargeConfig);
        let refused: [Change; 5] = [
            |config| config.capacity = AmpereSeconds::new(0),
            |config| config.voltage_error = Millivolts::new(0),
            |config| config.slow_time = Duration::ZERO,
            |config| config.empty_voltage = Millivolts::new(3_700),
            |config| config.full_voltage = Millivolts::new(3_700),
        ];
        assert_eq!(CONFIG().check(), Ok(()));
        for (index, change) in refused.into_iter().enumerate() {
            let mut config = CONFIG();
            change(&mut config);
            assert!(config.check().is_err(), "{index}");
        }
    }

    /// The estimator with a reading of every cell each 100 ms.
    struct Bench {
        now: Instant,
        counter: ChargeCounter,
        measurements: Measurements,
        estimator: ChargeEstimator,
    }

    impl Bench {
        /// Started with `stored`, near the end of the clock.
        fn new(stored: Option<ChargeEstimate>) -> Self {
            let now = Instant::from_millis(u32::MAX - 1_500);
            Self {
                now,
                counter: ChargeCounter::new(),
                measurements: Measurements::new(),
                estimator: ChargeEstimator::new(now, stored),
            }
        }

        /// 10 ms with this current in A, and the cells at `voltage`.
        fn step(&mut self, current: Option<i32>, voltage: f32) {
            self.now = self.now + Duration::from_millis(10);
            let current = current.map(|current| Milliamperes::new(current * 1_000));
            for _ in 0..10 {
                self.counter
                    .add_millisecond(current.unwrap_or(Milliamperes::ZERO));
            }
            let mut readings = [BoardReading::default(); BOARDS];
            if self.now.as_millis() / 10 % 10 == 0 {
                readings = [BoardReading {
                    cells: Some(CellReading {
                        converted: self.now,
                        voltages: [millivolts(voltage); CELLS_PER_BOARD],
                    }),
                    temperatures: None,
                }; BOARDS];
            }
            self.measurements.update_boards(self.now, &readings);
            self.estimator.step(
                self.now,
                current,
                self.counter,
                &readings,
                &self.measurements,
                &CONFIG(),
            );
        }

        fn started(charge: f32) -> Self {
            let mut bench = Self::new(None);
            assert_eq!(bench.estimator.estimate(), None);
            while bench.estimator.estimate().is_none() {
                bench.step(Some(0), OPEN_CIRCUIT.at(charge).0);
            }
            bench
        }

        fn lowest(&self) -> CellEstimate {
            self.estimator.estimate().unwrap().lowest()
        }
    }

    #[test]
    fn it_runs_once_a_second_with_the_charge_of_that_second() {
        let mut bench = Bench::started(0.6);
        let before = bench.lowest();
        for _ in 0..99 {
            bench.step(Some(100), 3.79 - 0.06);
            assert_eq!(bench.lowest(), before);
        }
        bench.step(Some(100), 3.79 - 0.06);
        let after = bench.lowest();
        assert_near(after.charge, 0.6 - 100.0 / 468_000.0, 1e-4);
        assert!(after.variance < before.variance);
    }

    /// The mean is zero, but the voltage gets the weight of 100 A.
    #[test]
    fn the_weight_of_a_voltage_uses_the_rms_current() {
        let corrected = |currents: [i32; 2]| {
            let mut bench = Bench::started(0.6);
            for step in 0..100 {
                bench.step(Some(currents[step / 50]), 3.89);
            }
            bench.lowest().charge - 0.6
        };
        let [rest, both] = [[0, 0], [100, -100]].map(corrected);

        // The slope is 1 V there, and 100 mV are too much. The variance of the
        // charge is 0.01, and that of the voltage 0.0625 and 0.2225.
        assert_near(rest, 0.1 * 0.01 / (0.01 + 0.0625), 2e-4);
        assert_near(both, 0.1 * 0.01 / (0.01 + 0.2225), 2e-4);
    }

    /// One cell is discharged for a quarter of the second. At 10 % an `f32` has
    /// steps of 7e-9, which are small enough to see that.
    #[test]
    fn the_estimate_follows_the_balancing_of_each_cell() {
        let mut bench = Bench::started(0.1);
        for step in 0..100 {
            let mut cells = cells(false);
            cells[3][1] = step < 25;
            bench.estimator.add_balancing(&cells);
            bench.step(Some(0), 3.48);
        }
        let estimates = *bench.estimator.estimate().unwrap().cells();
        let lost = estimates[0][0].charge - estimates[3][1].charge;
        // 3.48 V over 39 Ω for 79 % of 0.25 s is 0.018 A·s.
        let expected = 3.48 / 39.0 * 0.79 * 0.25 / 468_000.0;
        assert_near(lost, expected, 8e-9);
    }

    /// The filter goes on, and misses the charge of that time.
    #[test]
    fn a_current_that_is_lost_for_400_ms_adds_no_charge() {
        let run = |lost: usize| {
            let mut bench = Bench::started(0.6);
            for step in 0..200 {
                let current = (step >= lost).then_some(250);
                bench.step(current, 3.79 - 0.15);
            }
            bench.lowest().charge
        };

        assert_near(run(40) - run(0), 100.0 / 468_000.0, 2e-5);
    }

    #[test]
    fn a_second_without_any_current_or_voltage_changes_only_the_variance() {
        let mut bench = Bench::started(0.6);
        for _ in 0..100 {
            bench.step(Some(0), 3.79);
        }
        let before = bench.lowest();
        for _ in 0..100 {
            // The voltages say nothing without the current.
            bench.step(None, 4.1);
        }
        let after = bench.lowest();
        assert_eq!(after.charge, before.charge);
        assert!(after.variance >= before.variance);
    }
}
