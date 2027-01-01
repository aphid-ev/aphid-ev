//! When the BMS sends its cells and temperatures on Aphid-CAN, and in which order.
//!
//! The VCM balances to the lowest cell and ends a charge on the highest one.
//! The single values are there to log and show. The `contactors` wiki page
//! has the messages under "Aphid-CAN traffic".

use aphid_can::{
    CELL_EXTREMES_PERIOD_MS, CELL_VALUES_PERIOD_MS, CellExtremes, CellValues, TemperatureGroup,
    VoltageGroup,
};
use ecu_core::{Duration, Instant, Timeout};

use crate::measurements::Measurements;

/// The groups of a pack in the order in which they are sent: first the
/// voltages, then the temperatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Voltages(VoltageGroup),
    Temperatures(TemperatureGroup),
}

impl Group {
    const FIRST: Self = match VoltageGroup::new(0) {
        Some(group) => Self::Voltages(group),
        None => panic!("a pack has cells"),
    };

    /// The group after this one, and the first one after the last.
    fn next(self) -> Self {
        let next = match self {
            Self::Voltages(group) => VoltageGroup::new(group.get() + 1)
                .map(Self::Voltages)
                .or(TemperatureGroup::new(0).map(Self::Temperatures)),
            Self::Temperatures(group) => {
                TemperatureGroup::new(group.get() + 1).map(Self::Temperatures)
            }
        };
        next.unwrap_or(Self::FIRST)
    }
}

/// What to send in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Due {
    pub extremes: Option<CellExtremes>,
    pub values: Option<CellValues>,
}

/// The periods of both messages, and the group that is next.
#[derive(Debug, Clone)]
pub struct CellMessages {
    extremes: Timeout,
    values: Timeout,
    next: Group,
}

impl CellMessages {
    /// Both messages are sent for the first time a period after `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            extremes: Timeout::started(now, Duration::from_millis(CELL_EXTREMES_PERIOD_MS)),
            values: Timeout::started(now, Duration::from_millis(CELL_VALUES_PERIOD_MS)),
            next: Group::FIRST,
        }
    }

    /// The messages to send at `now`.
    pub fn step(&mut self, now: Instant, measurements: &Measurements) -> Due {
        let mut due = Due::default();
        if self.extremes.is_expired(now) {
            self.extremes.restart(now);
            due.extremes = Some(measurements.extremes(now));
        }
        if self.values.is_expired(now) {
            self.values.restart(now);
            due.values = Some(match self.next {
                Group::Voltages(group) => {
                    CellValues::Voltages(group, measurements.voltage_group(now, group))
                }
                Group::Temperatures(group) => {
                    CellValues::Temperatures(group, measurements.temperature_group(now, group))
                }
            });
            self.next = self.next.next();
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, CellReading, SENSORS_PER_BOARD};
    use aphid_can::{CellVoltage, Celsius};

    const CELLS: usize = BOARDS * CELLS_PER_BOARD;
    const SENSORS: usize = BOARDS * SENSORS_PER_BOARD;

    fn volts(millivolts: usize) -> Option<CellVoltage> {
        CellVoltage::from_millivolts(millivolts as u16)
    }

    fn degrees(degrees: usize) -> Option<Celsius> {
        Celsius::from_degrees(degrees as i8)
    }

    /// Cell `n` has 3700 mV and `n` more, and sensor `n` has 10 °C and `n`
    /// more.
    struct Bench {
        now: Instant,
        measurements: Measurements,
        messages: CellMessages,
        readings: [BoardReading; BOARDS],
        sent: Vec<(u32, Due)>,
    }

    impl Bench {
        fn new() -> Self {
            // The clock wraps after 200 ms.
            let now = Instant::from_millis(u32::MAX - 199);
            Self {
                now,
                measurements: Measurements::new(),
                messages: CellMessages::new(now),
                readings: std::array::from_fn(|board| BoardReading {
                    cells: Some(CellReading {
                        converted: now,
                        voltages: std::array::from_fn(|cell| {
                            volts(3_700 + board * CELLS_PER_BOARD + cell).unwrap()
                        }),
                    }),
                    temperatures: Some(std::array::from_fn(|sensor| {
                        degrees(10 + board * SENSORS_PER_BOARD + sensor).unwrap()
                    })),
                }),
                sent: Vec::new(),
            }
        }

        /// Runs `steps` steps, and gives what was sent with the number of the
        /// step.
        fn run(&mut self, steps: u32) -> Vec<(u32, Due)> {
            self.sent.clear();
            for step in 1..=steps {
                self.now = self.now + Duration::from_millis(10);
                self.measurements.update_boards(self.now, &self.readings);
                self.sent
                    .push((step, self.messages.step(self.now, &self.measurements)));
            }
            self.sent.clone()
        }

        fn extremes(&mut self, steps: u32) -> CellExtremes {
            let sent = self.run(steps);
            sent.iter()
                .filter_map(|(_, due)| due.extremes)
                .next_back()
                .unwrap()
        }

        /// Every cell and every sensor, as received in one round.
        fn values(&mut self) -> (Vec<Option<CellVoltage>>, Vec<Option<Celsius>>) {
            let mut cells = Vec::new();
            let mut sensors = Vec::new();
            for (_, due) in self.run(54) {
                match due.values {
                    Some(CellValues::Voltages(group, voltages)) => {
                        assert_eq!(usize::from(group.get()) * 2, cells.len());
                        cells.extend(voltages);
                    }
                    Some(CellValues::Temperatures(group, temperatures)) => {
                        assert_eq!(usize::from(group.get()) * 4, sensors.len());
                        sensors.extend(temperatures);
                    }
                    None => {}
                }
            }
            (cells, sensors)
        }
    }

    #[test]
    fn the_extremes_are_sent_every_100_ms_and_the_values_every_20_ms() {
        for (step, due) in Bench::new().run(200) {
            assert_eq!(due.extremes.is_some(), step % 10 == 0, "{step}");
            assert_eq!(due.values.is_some(), step % 2 == 0, "{step}");
        }
    }

    /// Two rounds, so that the second one begins with the first cell again.
    #[test]
    fn every_value_is_sent_in_540_ms() {
        let mut bench = Bench::new();
        for _ in 0..2 {
            let (cells, sensors) = bench.values();
            assert_eq!(
                cells,
                (0..CELLS).map(|n| volts(3_700 + n)).collect::<Vec<_>>()
            );
            assert_eq!(
                sensors,
                (0..SENSORS).map(|n| degrees(10 + n)).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn the_extremes_cover_every_board() {
        assert_eq!(
            Bench::new().extremes(10),
            CellExtremes {
                min_voltage: volts(3_700),
                max_voltage: volts(3_747),
                min_temperature: degrees(10),
                max_temperature: degrees(21),
            }
        );
    }

    /// Board 2 has neither the lowest nor the highest cell, but nobody knows
    /// that when it is silent.
    #[test]
    fn a_silent_board_makes_the_extremes_and_its_own_values_unknown() {
        let mut bench = Bench::new();
        bench.run(10);
        let known = bench.extremes(10);
        bench.readings[2] = BoardReading::default();
        // The last reading is 100 ms and 200 ms old in the next two messages,
        // and stale in the third.
        assert_eq!(bench.extremes(20), known);
        assert_eq!(bench.extremes(10), CellExtremes::default());

        bench.run(4);
        let (cells, sensors) = bench.values();
        for (cell, voltage) in cells.into_iter().enumerate() {
            assert_eq!(voltage.is_none(), cell / CELLS_PER_BOARD == 2, "{cell}");
        }
        for (sensor, temperature) in sensors.into_iter().enumerate() {
            assert_eq!(temperature.is_none(), sensor / SENSORS_PER_BOARD == 2);
        }
    }

    #[test]
    fn a_broken_sensor_does_not_hide_the_voltages() {
        let mut bench = Bench::new();
        bench.readings[5].temperatures = None;
        let extremes = bench.extremes(10);
        assert_eq!(extremes.min_voltage, volts(3_700));
        assert_eq!(extremes.max_voltage, volts(3_747));
        assert_eq!(extremes.min_temperature, None);
        assert_eq!(extremes.max_temperature, None);
    }

    #[test]
    fn everything_is_unknown_before_the_first_reading() {
        let mut bench = Bench::new();
        bench.readings = [BoardReading::default(); BOARDS];
        assert_eq!(bench.extremes(10), CellExtremes::default());
    }
}
