//! Which cells are discharged, so that both packs come down to the voltage
//! that the VCM sends.
//!
//! Safety-relevant: a wrong target must not empty the cells. The `bms` wiki
//! page has the rules under "Balancing".

use aphid_can::CellVoltage;
use ecu_core::{Bounds, Duration, Instant, Milliamperes, Millivolts, OutOfBounds};

use crate::inputs::{BOARDS, CELLS_PER_BOARD, PerCell};
use crate::measurements::{Measured, Measurements};

/// The part of the time that a balancing cell is discharged. The L9963E
/// pauses the balancing while it converts the cells, which takes up to 21 ms
/// of every 100 ms.
pub const DUTY: f32 = 0.79;

/// The BMS ignores a target below this. The lower bound is the voltage that
/// a discharge may bring the lowest cell to.
pub const BALANCING_FLOOR: Bounds<Millivolts> = Bounds {
    name: "balancing floor",
    min: Millivolts::new(3_200),
    max: Millivolts::new(4_100),
    default: Millivolts::new(3_600),
};
/// A cell starts to discharge more than this above the target.
pub const BALANCING_START: Bounds<Millivolts> = Bounds {
    name: "start of the balancing above the target",
    min: Millivolts::new(3),
    max: Millivolts::new(20),
    default: Millivolts::new(5),
};
/// A cell stops less than this above the target.
pub const BALANCING_STOP: Bounds<Millivolts> = Bounds {
    name: "end of the balancing above the target",
    min: Millivolts::ZERO,
    max: Millivolts::new(2),
    default: Millivolts::new(2),
};
/// No cell is discharged with this string current or more, in either
/// direction. Zero turns the balancing off.
pub const BALANCING_CURRENT: Bounds<Milliamperes> = Bounds {
    name: "string current that stops the balancing",
    min: Milliamperes::ZERO,
    max: Milliamperes::new(10_000),
    default: Milliamperes::new(5_000),
};
/// How long the string current has been below that before a cell is
/// discharged.
pub const BALANCING_REST: Bounds<Duration> = Bounds {
    name: "rest before the balancing",
    min: Duration::from_secs(10),
    max: Duration::from_secs(600),
    default: Duration::from_secs(60),
};

/// The parameters of the balancing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BalancingConfig {
    pub floor: Millivolts,
    pub start: Millivolts,
    pub stop: Millivolts,
    pub current: Milliamperes,
    pub rest: Duration,
}

impl BalancingConfig {
    /// Checks every parameter against its bounds. They keep the stop below
    /// the start.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        BALANCING_FLOOR.check(self.floor)?;
        BALANCING_START.check(self.start)?;
        BALANCING_STOP.check(self.stop)?;
        BALANCING_CURRENT.check(self.current)?;
        BALANCING_REST.check(self.rest)?;
        Ok(())
    }
}

impl Default for BalancingConfig {
    fn default() -> Self {
        Self {
            floor: BALANCING_FLOOR.default,
            start: BALANCING_START.default,
            stop: BALANCING_STOP.default,
            current: BALANCING_CURRENT.default,
            rest: BALANCING_REST.default,
        }
    }
}

/// Decides for each cell whether its balancing resistor is on.
#[derive(Debug, Clone)]
pub struct Balancer {
    /// Since when the string current has been low. `None` while it is high
    /// or not known.
    resting: Option<Instant>,
    cells: PerCell<bool>,
}

impl Balancer {
    pub const fn new() -> Self {
        Self {
            resting: None,
            cells: [[false; CELLS_PER_BOARD]; BOARDS],
        }
    }

    /// The cells that the last step discharges.
    pub const fn cells(&self) -> &PerCell<bool> {
        &self.cells
    }

    /// Runs one step at `now`. `target` is the voltage from the VCM, and
    /// `None` when the BMS does not follow it. Without a target that is
    /// allowed, or without every cell voltage, no cell is discharged.
    pub fn step(
        &mut self,
        now: Instant,
        target: Option<CellVoltage>,
        measurements: &Measurements,
        config: &BalancingConfig,
    ) -> PerCell<bool> {
        let low = matches!(
            measurements.current(now),
            Measured::Valid(current) if current.unsigned_abs() < config.current.unsigned_abs()
        );
        let rested = if low {
            now - *self.resting.get_or_insert(now) >= config.rest
        } else {
            self.resting = None;
            false
        };

        let target = target
            .map(Millivolts::from)
            .filter(|target| rested && *target >= config.floor);
        let (Some(target), Some(voltages)) = (target, measurements.every_cell(now)) else {
            self.cells = PerCell::default();
            return self.cells;
        };
        let cells = self.cells.iter_mut().flatten();
        for (on, voltage) in cells.zip(voltages.into_iter().flatten()) {
            let voltage = Millivolts::from(voltage);
            if voltage > target + config.start {
                *on = true;
            } else if voltage < target + config.stop {
                *on = false;
            }
        }
        self.cells
    }
}

impl Default for Balancer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{BoardReading, CellReading};

    const STEP: Duration = Duration::from_millis(10);

    fn cell(millivolts: u16) -> CellVoltage {
        CellVoltage::from_millivolts(millivolts).unwrap()
    }

    /// A balancer with measurements, where every cell but two is at the
    /// target of 4.000 V.
    struct Bench {
        now: Instant,
        config: BalancingConfig,
        measurements: Measurements,
        balancer: Balancer,
        target: Option<CellVoltage>,
        /// In mA. `None` without a measurement.
        current: Option<i32>,
        /// The voltages of cell 3 of board 2 and of cell 0 of board 5, in mV.
        cells: [u16; 2],
        /// The board that does not answer.
        silent: Option<usize>,
    }

    impl Bench {
        /// One that has not rested yet. The clock wraps during the rest.
        fn new(cells: [u16; 2]) -> Self {
            Self {
                now: Instant::from_millis(u32::MAX - 30_000),
                config: BalancingConfig::default(),
                measurements: Measurements::new(),
                balancer: Balancer::new(),
                target: Some(cell(4_000)),
                current: Some(0),
                cells,
                silent: None,
            }
        }

        fn rested(cells: [u16; 2]) -> Self {
            let mut bench = Self::new(cells);
            bench.run(6_001);
            bench
        }

        /// Runs `steps` steps, and says whether the two cells are discharged
        /// after the last one. No other cell may be.
        fn run(&mut self, steps: u32) -> [bool; 2] {
            for _ in 0..steps {
                self.now = self.now + STEP;
                let mut voltages = [[cell(4_000); CELLS_PER_BOARD]; BOARDS];
                [voltages[2][3], voltages[5][0]] = self.cells.map(cell);
                let mut readings = voltages.map(|voltages| BoardReading {
                    cells: Some(CellReading {
                        converted: self.now,
                        voltages,
                    }),
                    temperatures: None,
                });
                if let Some(board) = self.silent {
                    readings[board].cells = None;
                }
                self.measurements
                    .update_current(self.now, self.current.map(Milliamperes::new));
                self.measurements.update_boards(self.now, &readings);
                self.balancer
                    .step(self.now, self.target, &self.measurements, &self.config);
            }
            let mut cells = *self.balancer.cells();
            let two = [cells[2][3], cells[5][0]];
            [cells[2][3], cells[5][0]] = [false; 2];
            assert_eq!(cells, PerCell::default());
            two
        }
    }

    #[test]
    fn a_cell_starts_above_5_and_stops_below_2_millivolts() {
        let mut bench = Bench::rested([4_005, 4_006]);
        assert_eq!(bench.run(1), [false, true]);
        for (voltages, expected) in [
            ([4_004, 4_002], [false, true]),
            ([4_006, 4_001], [true, false]),
            ([4_003, 4_005], [true, false]),
            ([3_900, 4_500], [false, true]),
        ] {
            bench.cells = voltages;
            assert_eq!(bench.run(1), expected, "{voltages:?}");
        }
    }

    #[test]
    fn the_current_is_low_for_60_seconds_first() {
        for current in [0, 4_999, -4_999] {
            let mut bench = Bench::new([4_050; 2]);
            bench.current = Some(current);
            // The first step begins the time.
            assert_eq!(bench.run(6_000), [false; 2]);
            assert_eq!(bench.run(1), [true; 2]);
        }
    }

    /// Also a current that is not known, once its last value is stale.
    #[test]
    fn a_high_current_stops_it_and_starts_the_time_again() {
        for (current, steps) in [(Some(5_000), 1), (Some(-5_000), 1), (None, 25)] {
            let mut bench = Bench::rested([4_050; 2]);
            bench.current = current;
            assert_eq!(bench.run(steps - 1), [true; 2]);
            assert_eq!(bench.run(1), [false; 2]);

            bench.current = Some(0);
            assert_eq!(bench.run(6_000), [false; 2]);
            assert_eq!(bench.run(1), [true; 2]);
        }
    }

    #[test]
    fn it_stops_without_a_target() {
        let mut bench = Bench::rested([4_050; 2]);
        bench.target = None;
        assert_eq!(bench.run(1), [false; 2]);
        // The rest goes on meanwhile.
        bench.target = Some(cell(4_000));
        assert_eq!(bench.run(1), [true; 2]);
    }

    /// Also for the cells of the boards that answer.
    #[test]
    fn it_stops_when_a_cell_voltage_is_stale() {
        let mut bench = Bench::rested([4_050; 2]);
        bench.silent = Some(0);
        assert_eq!(bench.run(24), [true; 2]);
        assert_eq!(bench.run(1), [false; 2]);
        bench.silent = None;
        assert_eq!(bench.run(1), [true; 2]);
    }

    #[test]
    fn a_target_below_the_floor_is_ignored() {
        let mut bench = Bench::rested([4_050; 2]);
        bench.config.floor = Millivolts::new(4_000);
        assert_eq!(bench.run(1), [true; 2]);
        // The parameter counts from the step where it changes.
        bench.config.floor = Millivolts::new(4_001);
        assert_eq!(bench.run(1), [false; 2]);

        let mut bench = Bench::rested([4_050; 2]);
        let mut discharged = |target| {
            bench.target = Some(cell(target));
            bench.balancer.step(
                bench.now,
                bench.target,
                &bench.measurements,
                &BalancingConfig::default(),
            )
        };
        assert_eq!(discharged(3_599), PerCell::default());
        assert_eq!(discharged(3_600), [[true; CELLS_PER_BOARD]; BOARDS]);
    }

    #[test]
    fn parameters_outside_their_bounds_are_refused() {
        type Change = fn(&mut BalancingConfig);
        let refused: [Change; 5] = [
            |config| config.floor = Millivolts::new(3_199),
            // It would oscillate if the stop could reach the start.
            |config| config.start = Millivolts::new(2),
            |config| config.stop = Millivolts::new(3),
            |config| config.current = Milliamperes::new(-1),
            |config| config.rest = Duration::ZERO,
        ];
        assert_eq!(BalancingConfig::default().check(), Ok(()));
        for (index, change) in refused.into_iter().enumerate() {
            let mut config = BalancingConfig::default();
            change(&mut config);
            assert!(config.check().is_err(), "{index}");
        }
    }
}
