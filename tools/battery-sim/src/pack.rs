//! One pack of 48 cell pairs in series, with the differences between them.

use bms_control::inputs::{BOARDS, CELLS_PER_BOARD, PerCell};

use crate::cell::Cell;
use crate::random::Random;

/// The cells of a pack, which are in series.
pub const CELLS: usize = BOARDS * CELLS_PER_BOARD;

/// The balancing resistor of a cell in Ω.
const BALANCING_RESISTANCE: f64 = 39.0;
/// The part of the time that a balancing cell is discharged. The balancing
/// pauses for the 21 ms of the conversion in every 100 ms.
pub const BALANCING_DUTY: f64 = 0.79;

/// How much the cells differ, as standard deviations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    /// As a part of the capacity.
    pub capacity: f64,
    /// As a part of the resistance.
    pub resistance: f64,
    /// In the state of charge at the start, where 0.01 is 1 %.
    pub charge: f64,
}

impl Spread {
    /// Cells that are all the same.
    pub const NONE: Self = Self {
        capacity: 0.0,
        resistance: 0.0,
        charge: 0.0,
    };
}

/// An assumption for used modules that were charged to the same voltage.
impl Default for Spread {
    fn default() -> Self {
        Self {
            capacity: 0.01,
            resistance: 0.05,
            charge: 0.005,
        }
    }
}

/// The cells of one pack and their true state.
#[derive(Debug, Clone)]
pub struct Pack {
    cells: Vec<Cell>,
    /// Whether the balancing resistor of each cell is on.
    balancing: PerCell<bool>,
}

impl Pack {
    /// A rested pack, with cells around `charge` that differ by `spread`.
    /// `resistance` is the mean, as a part of the nominal one.
    pub fn new(
        charge: f64,
        resistance: f64,
        temperature: f64,
        spread: Spread,
        random: &mut Random,
    ) -> Self {
        let cells = (0..CELLS)
            .map(|_| {
                Cell::new(
                    1.0 + spread.capacity * random.normal(),
                    resistance * (1.0 + spread.resistance * random.normal()),
                    charge + spread.charge * random.normal(),
                    temperature,
                )
            })
            .collect();
        Self {
            cells,
            balancing: PerCell::default(),
        }
    }

    /// The cell at the pack negative is first.
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Turns the balancing resistor of each cell on or off. Their current
    /// stays inside the pack, so the shunt does not see it.
    pub fn balance(&mut self, cells: PerCell<bool>) {
        self.balancing = cells;
    }

    /// The voltage across the stack while `current` flows.
    pub fn voltage(&self, current: f64) -> f64 {
        self.cells.iter().map(|cell| cell.voltage(current)).sum()
    }

    /// The lowest and the highest cell voltage while `current` flows.
    pub fn voltage_range(&self, current: f64) -> (f64, f64) {
        Self::range(self.cells.iter().map(|cell| cell.voltage(current)))
    }

    /// The lowest and the highest state of charge.
    pub fn charge_range(&self) -> (f64, f64) {
        Self::range(self.cells.iter().map(Cell::charge))
    }

    /// The lowest and the highest temperature.
    pub fn temperature_range(&self) -> (f64, f64) {
        Self::range(self.cells.iter().map(Cell::temperature))
    }

    fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
        values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        })
    }

    /// Lets `current` flow through the string for `seconds`.
    pub fn advance(&mut self, current: f64, seconds: f64) {
        let balancing = self.balancing.iter().flatten();
        for (cell, balancing) in self.cells.iter_mut().zip(balancing) {
            let resistor = if *balancing {
                cell.voltage(current) / BALANCING_RESISTANCE * BALANCING_DUTY
            } else {
                0.0
            };
            cell.advance(current + resistor, seconds);
        }
    }

    /// Warms and cools every cell, as [`Cell::exchange_heat`].
    pub fn exchange_heat(&mut self, ambient: f64, seconds: f64) {
        for cell in &mut self.cells {
            cell.exchange_heat(ambient, seconds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(seed: u64) -> Pack {
        Pack::new(0.6, 1.0, 20.0, Spread::default(), &mut Random::new(seed, 0))
    }

    #[test]
    fn the_cells_differ_and_a_seed_repeats_them() {
        let (low, high) = pack(1).charge_range();
        assert!((0.57..0.6).contains(&low), "{low}");
        assert!((0.6..0.63).contains(&high), "{high}");
        assert_eq!(pack(1).charge_range(), (low, high));
        assert_ne!(pack(2).charge_range(), (low, high));
    }

    #[test]
    fn balancing_takes_charge_from_single_cells() {
        let mut pack = Pack::new(0.9, 1.0, 20.0, Spread::NONE, &mut Random::new(1, 0));
        let mut cells = PerCell::default();
        cells[0][5] = true;
        pack.balance(cells);
        for _ in 0..36_000 {
            pack.advance(0.0, 0.1);
        }

        // 4.1 V over 39 Ω for 79 % of an hour is 0.083 Ah.
        let lost = (0.9 - pack.cells()[5].charge()) * 130.0;
        assert!((0.082..0.084).contains(&lost), "{lost} Ah");
        assert_eq!(pack.cells()[4].charge(), 0.9);
    }
}
