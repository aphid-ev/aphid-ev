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
mod tests;
