//! What the BMS has measured, and whether it is recent enough to use.
//!
//! Safety-relevant: the current limits, the balancing and the open request
//! for a lost measurement depend on these ages. The `bms` wiki page has the
//! rules under "Age of the measurements".

use core::ops::Add;

use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, PerCell, SENSORS_PER_BOARD};
use aphid_can::{CellExtremes, CellVoltage, Celsius, TemperatureGroup, VoltageGroup};
use ecu_core::{Duration, Instant, Milliamperes, Millivolts};

/// The age from which a value is stale. The cells are read every 100 ms, so
/// one missed reading gives 200 ms and changes nothing.
pub const STALE: Duration = Duration::from_millis(250);
/// The age from which a value is invalid, and the BMS has lost the
/// measurement.
pub const INVALID: Duration = Duration::from_millis(500);

/// How far from a conversion the current may have been measured. Two steps,
/// so that one step without a valid current does not lose the reading.
const CURRENT_TOLERANCE: Duration = Duration::from_millis(20);
/// How many currents are kept. At 10 ms each they reach back 160 ms, and a
/// reading of the cells takes 77 ms.
const CURRENTS: usize = 16;

/// How far a value can be trusted, from its age. A later variant is worse,
/// so the largest of several is the state of them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Freshness {
    Valid,
    Stale,
    Invalid,
}

/// A value together with its state, so that no code can use the value
/// without a decision about its age.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measured<T> {
    Valid(T),
    /// The last valid value, which is now too old for the current limits.
    Stale(T),
    /// Never measured, or lost.
    Invalid,
}

impl<T> Measured<T> {
    pub const fn freshness(&self) -> Freshness {
        match self {
            Self::Valid(_) => Freshness::Valid,
            Self::Stale(_) => Freshness::Stale,
            Self::Invalid => Freshness::Invalid,
        }
    }

    /// The value, unless it is stale.
    pub fn valid(self) -> Option<T> {
        match self {
            Self::Valid(value) => Some(value),
            Self::Stale(_) | Self::Invalid => None,
        }
    }

    /// The last value, also when it is stale.
    pub fn last(self) -> Option<T> {
        match self {
            Self::Valid(value) | Self::Stale(value) => Some(value),
            Self::Invalid => None,
        }
    }
}

impl<T: Copy + Ord, const COUNT: usize> Measured<[T; COUNT]> {
    /// The lowest and the highest value on all `boards`, without those that
    /// are invalid.
    fn range(boards: [Self; BOARDS]) -> Option<(T, T)> {
        boards
            .into_iter()
            .filter_map(Self::last)
            .flatten()
            .fold(None, |range, value| {
                let (low, high) = range.unwrap_or((value, value));
                Some((low.min(value), high.max(value)))
            })
    }
}

impl<T: Copy + Default, const COUNT: usize> Measured<[T; COUNT]> {
    /// The values on all `boards`. `None` unless every board is valid.
    fn every(boards: [Self; BOARDS]) -> Option<[[T; COUNT]; BOARDS]> {
        let mut every = [[T::default(); COUNT]; BOARDS];
        for (values, board) in every.iter_mut().zip(boards) {
            *values = board.valid()?;
        }
        Some(every)
    }

    /// `WANTED` values from number `first` of all `boards` in a row. `None`
    /// for one that is not valid.
    fn part<const WANTED: usize>(boards: [Self; BOARDS], first: usize) -> [Option<T>; WANTED] {
        let values = boards.into_iter().flat_map(|board| {
            board
                .valid()
                .map_or([None; COUNT], |values| values.map(Some))
        });
        let mut part = [None; WANTED];
        for (slot, value) in part.iter_mut().zip(values.skip(first)) {
            *slot = value;
        }
        part
    }
}

/// The string current of the last steps, each with the end of the time that
/// it was measured in. The newest is first.
#[derive(Debug, Clone)]
struct CurrentHistory([Option<(Instant, Milliamperes)>; CURRENTS]);

impl CurrentHistory {
    const fn new() -> Self {
        Self([None; CURRENTS])
    }

    fn push(&mut self, measured: Instant, current: Milliamperes) {
        self.0.rotate_right(1);
        if let Some(first) = self.0.first_mut() {
            *first = Some((measured, current));
        }
    }

    /// The current that was measured while or just after `moment`.
    fn at(&self, moment: Instant) -> Option<Milliamperes> {
        self.0
            .iter()
            .flatten()
            // One from before the moment gives an age of days.
            .map(|(measured, current)| (*measured - moment, *current))
            .filter(|(after, _)| *after < CURRENT_TOLERANCE)
            .min_by_key(|(after, _)| *after)
            .map(|(_, current)| current)
    }
}

/// The lowest and the highest cell of one board, with the string current
/// from the moment of their conversion. They are kept together because a
/// voltage and a current from different moments make the current limit
/// swing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellSample {
    pub lowest: CellVoltage,
    pub highest: CellVoltage,
    /// Positive out of the battery.
    pub current: Milliamperes,
}

impl CellSample {
    fn new(voltages: [CellVoltage; CELLS_PER_BOARD], current: Milliamperes) -> Self {
        let [first, ..] = voltages;
        Self {
            lowest: voltages.into_iter().fold(first, Ord::min),
            highest: voltages.into_iter().fold(first, Ord::max),
            current,
        }
    }
}

/// What the current limits are calculated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackSample {
    /// The newest one of each board. They can be from different moments.
    pub boards: [CellSample; BOARDS],
    pub coldest: Celsius,
    pub warmest: Celsius,
}

/// The last valid value of one measurement and when it arrived.
#[derive(Debug, Clone, Copy)]
struct Latest<T>(Option<(Instant, T)>);

impl<T: Copy> Latest<T> {
    const fn new() -> Self {
        Self(None)
    }

    /// Takes a value that arrived at `now`. `None`, for one that is missing
    /// or that a check found to be wrong, leaves the last one and its age.
    fn update(&mut self, now: Instant, value: Option<T>) {
        if let Some(value) = value {
            self.0 = Some((now, value));
        }
    }

    fn get(&self, now: Instant) -> Measured<T> {
        match self.0 {
            Some((then, value)) if now - then < STALE => Measured::Valid(value),
            Some((then, value)) if now - then < INVALID => Measured::Stale(value),
            _ => Measured::Invalid,
        }
    }
}

/// Every measurement that the protection of the cells needs. All of them
/// are invalid until they have been measured once.
#[derive(Debug, Clone)]
pub struct Measurements {
    /// The cells and the sensors of a board have their own ages, so that a
    /// broken sensor does not hide the cell voltages.
    cells: [Latest<[CellVoltage; CELLS_PER_BOARD]>; BOARDS],
    samples: [Latest<CellSample>; BOARDS],
    temperatures: [Latest<[Celsius; SENSORS_PER_BOARD]>; BOARDS],
    /// Positive out of the battery.
    current: Latest<Milliamperes>,
    history: CurrentHistory,
}

impl Measurements {
    pub const fn new() -> Self {
        Self {
            cells: [Latest::new(); BOARDS],
            samples: [Latest::new(); BOARDS],
            temperatures: [Latest::new(); BOARDS],
            current: Latest::new(),
            history: CurrentHistory::new(),
        }
    }

    /// Takes what the cell boards have sent since the last step. A reading
    /// without a current from its moment gives no new sample for the current
    /// limits, but its voltages count.
    pub fn update_boards(&mut self, now: Instant, readings: &[BoardReading; BOARDS]) {
        for (cells, reading) in self.cells.iter_mut().zip(readings) {
            cells.update(now, reading.cells.map(|cells| cells.voltages));
        }
        for (sample, reading) in self.samples.iter_mut().zip(readings) {
            let new = reading.cells.and_then(|cells| {
                let current = self.history.at(cells.converted)?;
                Some(CellSample::new(cells.voltages, current))
            });
            sample.update(now, new);
        }
        for (temperatures, reading) in self.temperatures.iter_mut().zip(readings) {
            temperatures.update(now, reading.temperatures);
        }
    }

    /// Takes the corrected current from the shunt, which is the mean since
    /// the last step.
    pub fn update_current(&mut self, now: Instant, current: Option<Milliamperes>) {
        self.current.update(now, current);
        if let Some(current) = current {
            self.history.push(now, current);
        }
    }

    /// The voltages of the cells on each board, the board at the pack
    /// negative first.
    pub fn cells(&self, now: Instant) -> [Measured<[CellVoltage; CELLS_PER_BOARD]>; BOARDS] {
        self.cells.map(|cells| cells.get(now))
    }

    /// The lowest and the highest cell voltage, also when they are stale.
    pub fn voltage_range(&self, now: Instant) -> Option<(CellVoltage, CellVoltage)> {
        Measured::range(self.cells(now))
    }

    /// The voltage of every cell. `None` unless all of them are valid.
    pub fn every_cell(&self, now: Instant) -> Option<PerCell<CellVoltage>> {
        Measured::every(self.cells(now))
    }

    /// The sum of every cell voltage. `None` unless all of them are valid.
    pub fn cell_sum(&self, now: Instant) -> Option<Millivolts> {
        self.every_cell(now).map(|cells| {
            cells
                .into_iter()
                .flatten()
                .map(Millivolts::from)
                .fold(Millivolts::ZERO, Add::add)
        })
    }

    /// The temperatures on each board, in the same order.
    pub fn temperatures(&self, now: Instant) -> [Measured<[Celsius; SENSORS_PER_BOARD]>; BOARDS] {
        self.temperatures.map(|temperatures| temperatures.get(now))
    }

    /// The lowest and the highest temperature, also when they are stale.
    pub fn temperature_range(&self, now: Instant) -> Option<(Celsius, Celsius)> {
        Measured::range(self.temperatures(now))
    }

    /// The lowest and the highest cell and temperature, to send on Aphid-CAN. The
    /// voltages are `None` unless every cell is valid, because one that is
    /// missing may be the lowest or the highest. The same holds for the
    /// temperatures.
    pub fn extremes(&self, now: Instant) -> CellExtremes {
        let voltages = self.every_cell(now);
        let voltages = voltages.iter().flatten().flatten().copied();
        let temperatures = Measured::every(self.temperatures(now));
        let temperatures = temperatures.iter().flatten().flatten().copied();
        CellExtremes {
            min_voltage: voltages.clone().min(),
            max_voltage: voltages.max(),
            min_temperature: temperatures.clone().min(),
            max_temperature: temperatures.max(),
        }
    }

    /// The voltages of the cells in `group`. `None` for one that is not valid.
    pub fn voltage_group(&self, now: Instant, group: VoltageGroup) -> [Option<CellVoltage>; 2] {
        Measured::part(self.cells(now), usize::from(group.get()) * 2)
    }

    /// The temperatures of the sensors in `group`. `None` for one that is not
    /// valid.
    pub fn temperature_group(&self, now: Instant, group: TemperatureGroup) -> [Option<Celsius>; 4] {
        Measured::part(self.temperatures(now), usize::from(group.get()) * 4)
    }

    /// The string current, positive out of the battery.
    pub fn current(&self, now: Instant) -> Measured<Milliamperes> {
        self.current.get(now)
    }

    /// What the current limits need. It is as old as the oldest measurement,
    /// and not valid while any of them is stale.
    pub fn sample(&self, now: Instant) -> Measured<PackSample> {
        let mut boards = [CellSample::default(); BOARDS];
        let mut state = self.freshness(now);
        for (board, sample) in boards.iter_mut().zip(self.samples) {
            let sample = sample.get(now);
            state = state.max(sample.freshness());
            if let Some(value) = sample.last() {
                *board = value;
            }
        }
        let Some((coldest, warmest)) = self.temperature_range(now) else {
            return Measured::Invalid;
        };
        let sample = PackSample {
            boards,
            coldest,
            warmest,
        };

        match state {
            Freshness::Valid => Measured::Valid(sample),
            Freshness::Stale => Measured::Stale(sample),
            Freshness::Invalid => Measured::Invalid,
        }
    }

    /// The state of all measurements together, which is that of the oldest.
    pub fn freshness(&self, now: Instant) -> Freshness {
        let cells = self.cells(now).map(|cells| cells.freshness());
        let temperatures = self.temperatures(now).map(|sensors| sensors.freshness());

        cells
            .into_iter()
            .chain(temperatures)
            .fold(self.current(now).freshness(), Ord::max)
    }
}

impl Default for Measurements {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::CellReading;

    const CURRENT: Milliamperes = Milliamperes::new(42_000);

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    fn volts(millivolts: u16) -> CellVoltage {
        CellVoltage::from_millivolts(millivolts).unwrap()
    }

    fn celsius(degrees: i8) -> Celsius {
        Celsius::from_degrees(degrees).unwrap()
    }

    fn board() -> BoardReading {
        BoardReading {
            cells: Some(CellReading {
                converted: ms(0),
                voltages: [volts(3_700); CELLS_PER_BOARD],
            }),
            temperatures: Some([celsius(20); SENSORS_PER_BOARD]),
        }
    }

    /// Every value measured at `now`.
    fn measured(now: Instant) -> Measurements {
        let mut measurements = Measurements::new();
        measurements.update_boards(now, &[board(); BOARDS]);
        measurements.update_current(now, Some(CURRENT));
        measurements
    }

    #[test]
    fn the_age_decides_at_these_borders() {
        let measurements = measured(ms(1_000));

        for (now, expected) in [
            (1_000, Measured::Valid(CURRENT)),
            // One missed reading of the cells.
            (1_200, Measured::Valid(CURRENT)),
            (1_249, Measured::Valid(CURRENT)),
            (1_250, Measured::Stale(CURRENT)),
            (1_499, Measured::Stale(CURRENT)),
            (1_500, Measured::Invalid),
            (9_000, Measured::Invalid),
        ] {
            assert_eq!(measurements.current(ms(now)), expected, "{now} ms");
            assert_eq!(measurements.freshness(ms(now)), expected.freshness());
            assert_eq!(
                measurements.cells(ms(now))[5].freshness(),
                expected.freshness()
            );
            assert_eq!(
                measurements.temperatures(ms(now))[5].freshness(),
                expected.freshness()
            );
        }
    }

    /// Each value is measured in turn, and all but the last are not enough.
    #[test]
    fn everything_is_invalid_until_each_value_has_been_read() {
        let now = ms(10);
        let mut measurements = Measurements::new();
        assert_eq!(measurements.freshness(now), Freshness::Invalid);

        measurements.update_current(now, Some(CURRENT));
        for index in 0..BOARDS {
            for reading in [
                BoardReading {
                    temperatures: None,
                    ..board()
                },
                BoardReading {
                    cells: None,
                    ..board()
                },
            ] {
                assert_eq!(measurements.freshness(now), Freshness::Invalid);
                assert_eq!(measurements.sample(now), Measured::Invalid);
                let mut readings = [BoardReading::default(); BOARDS];
                readings[index] = reading;
                measurements.update_boards(now, &readings);
            }
        }
        assert_eq!(measurements.freshness(now), Freshness::Valid);
    }

    #[test]
    fn a_missing_current_is_invalid_even_with_every_board() {
        let mut measurements = Measurements::new();
        measurements.update_boards(ms(0), &[board(); BOARDS]);

        assert_eq!(measurements.freshness(ms(0)), Freshness::Invalid);
    }

    #[test]
    fn one_silent_board_among_six_decides_for_all() {
        for silent in 0..BOARDS {
            let mut measurements = measured(ms(0));
            let mut readings = [board(); BOARDS];
            readings[silent] = BoardReading::default();
            for now in (100..=500).step_by(100) {
                measurements.update_boards(ms(now), &readings);
                measurements.update_current(ms(now), Some(CURRENT));

                let expected = match now {
                    ..250 => Freshness::Valid,
                    250..500 => Freshness::Stale,
                    _ => Freshness::Invalid,
                };
                assert_eq!(measurements.freshness(ms(now)), expected, "{now} ms");
            }

            // The other boards are still known.
            for (index, cells) in measurements.cells(ms(500)).into_iter().enumerate() {
                assert_eq!(cells == Measured::Invalid, index == silent);
            }
        }
    }

    #[test]
    fn a_broken_sensor_does_not_hide_the_cells_of_its_board() {
        let mut measurements = measured(ms(0));
        let mut readings = [board(); BOARDS];
        readings[2].temperatures = None;
        for now in (100..=500).step_by(100) {
            measurements.update_boards(ms(now), &readings);
            measurements.update_current(ms(now), Some(CURRENT));
        }

        assert_eq!(measurements.freshness(ms(500)), Freshness::Invalid);
        assert_eq!(measurements.temperatures(ms(500))[2], Measured::Invalid);
        assert_eq!(
            measurements.cells(ms(500))[2],
            Measured::Valid([volts(3_700); CELLS_PER_BOARD])
        );
    }

    #[test]
    fn a_new_value_replaces_an_old_one_and_its_age() {
        let mut measurements = measured(ms(0));
        measurements.update_current(ms(400), Some(Milliamperes::new(-5_000)));

        assert_eq!(
            measurements.current(ms(600)),
            Measured::Valid(Milliamperes::new(-5_000))
        );
    }

    #[test]
    fn a_current_that_is_not_measured_keeps_its_age() {
        let mut measurements = measured(ms(0));
        for now in (10..=500).step_by(10) {
            measurements.update_current(ms(now), None);
        }

        assert_eq!(measurements.current(ms(249)), Measured::Valid(CURRENT));
        assert_eq!(measurements.current(ms(250)), Measured::Stale(CURRENT));
        assert_eq!(measurements.current(ms(500)), Measured::Invalid);
    }

    #[test]
    fn it_works_across_the_wrap_of_the_clock() {
        let measurements = measured(ms(u32::MAX - 99));

        assert_eq!(measurements.freshness(ms(149)), Freshness::Valid);
        assert_eq!(measurements.freshness(ms(150)), Freshness::Stale);
        assert_eq!(measurements.freshness(ms(400)), Freshness::Invalid);
    }

    #[test]
    fn the_sum_of_the_cells_needs_every_cell_valid() {
        let reading = BoardReading {
            temperatures: None,
            ..board()
        };
        let mut last_missing = [reading; BOARDS];
        last_missing[BOARDS - 1] = BoardReading::default();

        let mut measurements = Measurements::new();
        measurements.update_boards(Instant::ZERO, &last_missing);
        assert_eq!(measurements.cell_sum(Instant::ZERO), None);

        measurements.update_boards(Instant::ZERO, &[reading; BOARDS]);
        let sum = Some(Millivolts::new(177_600));
        assert_eq!(measurements.cell_sum(Instant::from_millis(249)), sum);
        // The last board is stale, and the others are not.
        measurements.update_boards(Instant::from_millis(249), &last_missing);
        assert_eq!(measurements.cell_sum(Instant::from_millis(250)), None);
    }

    /// One board that converted at `converted`, with a cell of its own.
    fn reading(converted: u32, millivolts: u16) -> [BoardReading; BOARDS] {
        let mut voltages = [volts(3_700); CELLS_PER_BOARD];
        voltages[3] = volts(millivolts);
        let cells = CellReading {
            converted: ms(converted),
            voltages,
        };
        [BoardReading {
            cells: Some(cells),
            ..board()
        }; BOARDS]
    }

    fn valid(measurements: &Measurements, now: u32) -> PackSample {
        match measurements.sample(ms(now)) {
            Measured::Valid(sample) => sample,
            other => panic!("{other:?}"),
        }
    }

    /// The current rises by 1 A in every step, and a reading takes 77 ms.
    #[test]
    fn a_sample_has_the_current_from_the_moment_of_the_conversion() {
        let mut measurements = Measurements::new();
        for step in 1..=20 {
            let current = Milliamperes::new(step as i32 * 1_000);
            measurements.update_current(ms(step * 10), Some(current));
        }
        for (converted, amperes) in [(100, 10), (101, 11), (110, 11), (123, 13)] {
            measurements.update_boards(ms(200), &reading(converted, 3_500));
            let sample = valid(&measurements, 200);
            assert_eq!(
                sample.boards,
                [CellSample {
                    lowest: volts(3_500),
                    highest: volts(3_700),
                    current: Milliamperes::new(amperes * 1_000),
                }; BOARDS],
                "{converted} ms"
            );
        }
    }

    #[test]
    fn a_reading_without_a_current_from_its_moment_gives_no_sample() {
        let mut measurements = Measurements::new();
        measurements.update_current(ms(100), Some(CURRENT));
        measurements.update_boards(ms(170), &reading(95, 3_600));
        let before = valid(&measurements, 170);

        // The one at 110 ms is lost, and the next is close enough.
        measurements.update_current(ms(120), Some(Milliamperes::ZERO));
        measurements.update_boards(ms(180), &reading(101, 3_500));
        assert_ne!(valid(&measurements, 180), before);
        let before = valid(&measurements, 180);

        // No current from 121 to 200 ms, and one in the future.
        for (now, converted) in [(200, 121), (200, 160), (200, 300)] {
            measurements.update_current(ms(200), Some(CURRENT));
            measurements.update_boards(ms(now), &reading(converted, 3_400));
            assert_eq!(valid(&measurements, now), before, "{converted} ms");
        }
        // The voltages are known, but too old together with a current.
        assert_eq!(measurements.freshness(ms(440)), Freshness::Valid);
        assert_eq!(measurements.sample(ms(440)).freshness(), Freshness::Stale);
    }

    #[test]
    fn a_sample_has_the_coldest_and_the_warmest_sensor() {
        let mut measurements = measured(ms(0));
        let mut readings = [board(); BOARDS];
        readings[1].temperatures = Some([celsius(-3), celsius(21)]);
        readings[4].temperatures = Some([celsius(20), celsius(38)]);
        measurements.update_current(ms(0), Some(CURRENT));
        measurements.update_boards(ms(0), &readings);

        let sample = valid(&measurements, 0);
        assert_eq!(sample.coldest, celsius(-3));
        assert_eq!(sample.warmest, celsius(38));
    }
}
