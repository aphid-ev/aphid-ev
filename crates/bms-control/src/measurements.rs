//! What the BMS has measured, and whether it is recent enough to use.
//!
//! Safety-relevant: the current limits, the balancing and the open request
//! for a lost measurement depend on these ages. The `bms` wiki page has the
//! rules under "Age of the measurements".

use core::ops::Add;

use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, SENSORS_PER_BOARD};
use can2::{AliveCounter, CellVoltage, Celsius, Numbered, StringCurrent};
use ecu_core::{Duration, Instant, Milliamperes, Millivolts};

/// The age from which a value is stale. The cells are read every 100 ms, so
/// one missed reading gives 200 ms and changes nothing.
pub const STALE: Duration = Duration::from_millis(250);
/// The age from which a value is invalid, and the BMS has lost the
/// measurement.
pub const INVALID: Duration = Duration::from_millis(500);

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
    temperatures: [Latest<[Celsius; SENSORS_PER_BOARD]>; BOARDS],
    /// Positive out of the battery.
    current: Latest<Milliamperes>,
    /// Of the last message with the current. Only the rear BMS has one.
    counter: Option<AliveCounter>,
}

impl Measurements {
    pub const fn new() -> Self {
        Self {
            cells: [Latest::new(); BOARDS],
            temperatures: [Latest::new(); BOARDS],
            current: Latest::new(),
            counter: None,
        }
    }

    /// Takes what the cell boards have sent since the last step.
    pub fn update_boards(&mut self, now: Instant, readings: &[BoardReading; BOARDS]) {
        for (cells, reading) in self.cells.iter_mut().zip(readings) {
            cells.update(now, reading.cells);
        }
        for (temperatures, reading) in self.temperatures.iter_mut().zip(readings) {
            temperatures.update(now, reading.temperatures);
        }
    }

    /// Takes the corrected current of the front BMS's own shunt.
    pub fn update_current(&mut self, now: Instant, current: Option<Milliamperes>) {
        self.current.update(now, current);
    }

    /// Takes the current that the front BMS sent. A message with the alive
    /// counter of the one before it is old content, and one with an unknown
    /// current has no value.
    pub fn receive_current(&mut self, now: Instant, received: Numbered<Option<StringCurrent>>) {
        let before = self.counter.replace(received.counter);
        if before != Some(received.counter) {
            self.current.update(now, received.message.map(Into::into));
        }
    }

    /// The voltages of the cells on each board, the board at the pack
    /// negative first.
    pub fn cells(&self, now: Instant) -> [Measured<[CellVoltage; CELLS_PER_BOARD]>; BOARDS] {
        self.cells.map(|cells| cells.get(now))
    }

    /// The sum of every cell voltage. `None` unless all of them are valid.
    pub fn cell_sum(&self, now: Instant) -> Option<Millivolts> {
        self.cells(now)
            .into_iter()
            .try_fold(Millivolts::ZERO, |sum, board| match board {
                Measured::Valid(cells) => {
                    Some(cells.into_iter().map(Millivolts::from).fold(sum, Add::add))
                }
                Measured::Stale(_) | Measured::Invalid => None,
            })
    }

    /// The temperatures on each board, in the same order.
    pub fn temperatures(&self, now: Instant) -> [Measured<[Celsius; SENSORS_PER_BOARD]>; BOARDS] {
        self.temperatures.map(|temperatures| temperatures.get(now))
    }

    /// The string current, positive out of the battery.
    pub fn current(&self, now: Instant) -> Measured<Milliamperes> {
        self.current.get(now)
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
            cells: Some([volts(3_700); CELLS_PER_BOARD]),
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

    fn sent(deciamperes: i16, count: u8) -> Numbered<Option<StringCurrent>> {
        Numbered {
            message: StringCurrent::from_deciamperes(deciamperes),
            counter: AliveCounter::new(count),
        }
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
    fn the_rear_bms_loses_a_current_that_stops_arriving() {
        let mut measurements = Measurements::new();
        measurements.receive_current(ms(0), sent(-120, 0));

        let current = Milliamperes::new(-12_000);
        assert_eq!(measurements.current(ms(249)), Measured::Valid(current));
        assert_eq!(measurements.current(ms(250)), Measured::Stale(current));
        assert_eq!(measurements.current(ms(500)), Measured::Invalid);
    }

    /// A front BMS that hangs can still send, with content that does not change.
    #[test]
    fn a_repeated_counter_is_not_a_new_current() {
        let mut measurements = Measurements::new();
        for now in (0..=500).step_by(10) {
            measurements.receive_current(ms(now), sent(120, 7));
        }

        assert_eq!(measurements.current(ms(500)), Measured::Invalid);
        measurements.receive_current(ms(510), sent(130, 8));
        assert_eq!(
            measurements.current(ms(510)),
            Measured::Valid(Milliamperes::new(13_000))
        );
    }

    #[test]
    fn an_unknown_current_does_not_reset_the_age() {
        let mut measurements = Measurements::new();
        measurements.receive_current(ms(0), sent(120, 0));
        for count in 1..=50 {
            let now = ms(u32::from(count) * 10);
            measurements.receive_current(now, sent(i16::MIN, count));
        }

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
            cells: Some([CellVoltage::from_millivolts(3_700).unwrap(); CELLS_PER_BOARD]),
            temperatures: None,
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
}
