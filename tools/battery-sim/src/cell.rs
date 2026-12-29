//! The model of one cell pair, which is two Zoe cells in parallel.
//!
//! It has two time constants where the filter of the BMS has one, and its
//! own table of the open-circuit voltage. The filter is then not tested
//! against a copy of itself.

/// The nominal capacity of a cell pair in A·s, which is 130 Ah.
pub const CAPACITY: f64 = 130.0 * 3600.0;

/// The open-circuit voltage at every 5 % of the charge, for a typical NMC
/// cell. Approximate, and not from a measurement.
const OCV: [f64; 21] = [
    3.000, 3.400, 3.480, 3.540, 3.575, 3.600, 3.620, 3.638, 3.656, 3.678, 3.706, 3.745, 3.792,
    3.842, 3.893, 3.944, 3.995, 4.046, 4.098, 4.148, 4.200,
];

/// The resistance that acts at once, in Ω at 25 °C.
const R0: f64 = 0.60e-3;
/// Two parts of the resistance that build up and fade: Ω at 25 °C, and the
/// time constant in seconds.
const FAST: (f64, f64) = (0.15e-3, 15.0);
const SLOW: (f64, f64) = (0.20e-3, 300.0);

/// How fast the resistance rises in the cold, in kelvin. This doubles it
/// from 25 °C to 5 °C.
const ACTIVATION: f64 = 3_000.0;
const KELVIN: f64 = 273.15;

/// The heat capacity of a cell pair in J/K, for about 1.9 kg.
const HEAT_CAPACITY: f64 = 1_900.0;
/// The heat that a cell pair gives to the air, in W/K. It cools with a time
/// constant of about three hours.
const COOLING: f64 = 0.18;

/// One cell pair and its true state.
#[derive(Debug, Clone)]
pub struct Cell {
    /// In A·s.
    capacity: f64,
    /// Of this cell, as a part of the nominal one.
    resistance: f64,
    /// From 0 to 1. The model accepts values outside, so that a test sees a
    /// cell that was overcharged.
    charge: f64,
    /// The voltage over the fast and the slow part of the resistance.
    fast: f64,
    slow: f64,
    /// In °C.
    temperature: f64,
    /// What the temperature multiplies the resistance with.
    cold: f64,
    /// Heat in J that [`Cell::exchange_heat`] has not taken yet.
    heat: f64,
}

impl Cell {
    /// A rested cell. `capacity` and `resistance` are parts of the nominal
    /// ones.
    pub fn new(capacity: f64, resistance: f64, charge: f64, temperature: f64) -> Self {
        Self {
            capacity: capacity * CAPACITY,
            resistance,
            charge,
            fast: 0.0,
            slow: 0.0,
            temperature,
            cold: Self::cold(temperature),
            heat: 0.0,
        }
    }

    /// The open-circuit voltage at `charge`. Outside 0 to 1 it continues
    /// with the slope of the end of the table.
    pub fn open_circuit_voltage(charge: f64) -> f64 {
        let position = charge * (OCV.len() - 1) as f64;
        let index = (position.max(0.0) as usize).min(OCV.len() - 2);
        OCV[index] + (OCV[index + 1] - OCV[index]) * (position - index as f64)
    }

    fn cold(temperature: f64) -> f64 {
        let inverse = |celsius: f64| 1.0 / (celsius + KELVIN);
        (ACTIVATION * (inverse(temperature) - inverse(25.0))).exp()
    }

    /// The state of charge, from 0 to 1 of this cell's own capacity.
    pub fn charge(&self) -> f64 {
        self.charge
    }

    /// In A·s.
    pub fn capacity(&self) -> f64 {
        self.capacity
    }

    /// In °C.
    pub fn temperature(&self) -> f64 {
        self.temperature
    }

    /// The resistance that acts at once, in Ω at the present temperature.
    pub fn resistance(&self) -> f64 {
        R0 * self.resistance * self.cold
    }

    /// The voltage at the terminals while `current` flows.
    pub fn voltage(&self, current: f64) -> f64 {
        Self::open_circuit_voltage(self.charge)
            - current * self.resistance()
            - self.fast
            - self.slow
    }

    /// Lets `current` flow for `seconds`, which are far fewer than the
    /// shortest time constant.
    pub fn advance(&mut self, current: f64, seconds: f64) {
        self.charge -= current * seconds / self.capacity;

        let scale = self.resistance * self.cold * current;
        self.heat += current * (current * self.resistance() + self.fast + self.slow) * seconds;
        self.fast += (scale * FAST.0 - self.fast) * seconds / FAST.1;
        self.slow += (scale * SLOW.0 - self.slow) * seconds / SLOW.1;
    }

    /// Warms the cell with the losses since the last call, and cools it for
    /// `seconds` in air of `ambient` °C. The temperature changes slowly, so
    /// once a second is enough.
    pub fn exchange_heat(&mut self, ambient: f64, seconds: f64) {
        let lost = (self.temperature - ambient) * COOLING * seconds;
        self.temperature += (std::mem::take(&mut self.heat) - lost) / HEAT_CAPACITY;
        self.cold = Self::cold(self.temperature);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drop in Ω after `seconds` of 100 A, without the change of the
    /// open-circuit voltage.
    fn drop_after(cell: &mut Cell, seconds: u32) -> f64 {
        for _ in 0..seconds * 100 {
            cell.advance(100.0, 0.01);
        }
        (Cell::open_circuit_voltage(cell.charge()) - cell.voltage(100.0)) / 100.0
    }

    fn cell(temperature: f64) -> Cell {
        Cell::new(1.0, 1.0, 0.8, temperature)
    }

    #[test]
    fn the_open_circuit_voltage_rises_everywhere() {
        let voltages: Vec<f64> = (-10..=1_010)
            .map(|step| Cell::open_circuit_voltage(f64::from(step) / 1_000.0))
            .collect();

        assert!(voltages.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(Cell::open_circuit_voltage(0.0), 3.0);
        assert!((Cell::open_circuit_voltage(1.0) - 4.2).abs() < 1e-9);
    }

    #[test]
    fn an_hour_at_the_capacity_empties_it() {
        let mut cell = Cell::new(0.98, 1.0, 1.0, 25.0);
        let current = cell.capacity() / 3600.0;
        for _ in 0..360_000 {
            cell.advance(current, 0.01);
        }
        assert!(cell.charge().abs() < 1e-9, "{}", cell.charge());
    }

    /// The table of `R` on the `bms` wiki page is above the resistance after
    /// 10 s, and below twice that.
    #[test]
    fn the_resistance_fits_the_table_of_the_bms() {
        for (temperature, table) in [
            (-10.0, 4.0e-3),
            (0.0, 3.0e-3),
            (10.0, 2.0e-3),
            (25.0, 1.0e-3),
        ] {
            let resistance = drop_after(&mut cell(temperature), 10);
            assert!(
                (table / 2.0..table).contains(&resistance),
                "{temperature} °C: {resistance}"
            );
        }
    }

    #[test]
    fn the_drop_builds_up_and_fades_with_two_time_constants() {
        let mut cell = cell(25.0);
        let first = drop_after(&mut cell, 0);
        let minute = drop_after(&mut cell, 60);
        let later = drop_after(&mut cell, 1_740);
        assert!((first - 0.60e-3).abs() < 1e-6, "{first}");
        assert!((0.77e-3..0.80e-3).contains(&minute), "{minute}");
        assert!((0.94e-3..0.95e-3).contains(&later), "{later}");

        // After a minute of rest the fast part has gone and the slow one not.
        let relaxing = |cell: &Cell| Cell::open_circuit_voltage(cell.charge()) - cell.voltage(0.0);
        for _ in 0..6_000 {
            cell.advance(0.0, 0.01);
        }
        assert!((0.015..0.018).contains(&relaxing(&cell)));
        for _ in 0..360_000 {
            cell.advance(0.0, 0.01);
        }
        assert!(relaxing(&cell) < 1e-6);
    }

    #[test]
    fn losses_warm_it_and_the_air_cools_it() {
        let mut cell = cell(0.0);
        let cold = cell.resistance();
        for _ in 0..600 {
            cell.advance(100.0, 1.0);
            cell.exchange_heat(0.0, 1.0);
        }
        let warm = cell.temperature();
        assert!((3.0..10.0).contains(&warm), "{warm}");
        assert!(cell.resistance() < cold);

        for _ in 0..3_600 {
            cell.exchange_heat(0.0, 1.0);
        }
        assert!((0.0..warm).contains(&cell.temperature()));
    }
}
