//! When the BMS sends its cells and temperatures on Aphid-CAN, and in which order.
//!
//! The VCM balances to the lowest cell and ends a charge on the highest one.
//! The single values are there to log and show. The `contactors` wiki page
//! has the messages under "Aphid-CAN traffic".

use aphid_can::{
    CELL_EXTREMES_PERIOD_MS, CELL_TEMPERATURES_PERIOD_MS, CELL_VOLTAGES_PERIOD_MS, CellExtremes,
    CellTemperatures, CellVoltages, Group, TemperatureGroup, VoltageGroup,
};
use ecu_core::{Duration, Instant, Timeout};

use crate::measurements::Measurements;

/// What to send in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Due {
    pub extremes: Option<CellExtremes>,
    pub voltages: Option<CellVoltages>,
    pub temperatures: Option<CellTemperatures>,
}

/// The groups of one message in turn, one in each period.
#[derive(Debug, Clone)]
struct Round<const COUNT: u8> {
    timeout: Timeout,
    next: Group<COUNT>,
}

impl<const COUNT: u8> Round<COUNT> {
    const fn new(now: Instant, period_ms: u32) -> Self {
        Self {
            timeout: Timeout::started(now, Duration::from_millis(period_ms)),
            next: Group::FIRST,
        }
    }

    /// The group to send at `now`, if there is one.
    fn step(&mut self, now: Instant) -> Option<Group<COUNT>> {
        if !self.timeout.is_expired(now) {
            return None;
        }
        self.timeout.restart(now);
        let group = self.next;
        self.next = group.next();
        Some(group)
    }
}

/// The periods of the three messages, and the groups that are next.
#[derive(Debug, Clone)]
pub struct CellMessages {
    extremes: Timeout,
    voltages: Round<{ VoltageGroup::COUNT }>,
    temperatures: Round<{ TemperatureGroup::COUNT }>,
}

impl CellMessages {
    /// Each message is sent for the first time a period after `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            extremes: Timeout::started(now, Duration::from_millis(CELL_EXTREMES_PERIOD_MS)),
            voltages: Round::new(now, CELL_VOLTAGES_PERIOD_MS),
            temperatures: Round::new(now, CELL_TEMPERATURES_PERIOD_MS),
        }
    }

    /// The messages to send at `now`.
    pub fn step(&mut self, now: Instant, measurements: &Measurements) -> Due {
        let extremes = self.extremes.is_expired(now).then(|| {
            self.extremes.restart(now);
            measurements.extremes(now)
        });

        Due {
            extremes,
            voltages: self.voltages.step(now).map(|group| CellVoltages {
                group,
                voltages: measurements.voltage_group(now, group),
            }),
            temperatures: self.temperatures.step(now).map(|group| CellTemperatures {
                group,
                temperatures: measurements.temperature_group(now, group),
            }),
        }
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

        /// Every cell, as received in one round of 480 ms.
        fn cells(&mut self) -> Vec<Option<CellVoltage>> {
            let mut cells = Vec::new();
            for CellVoltages { group, voltages } in
                self.run(48).into_iter().filter_map(|(_, due)| due.voltages)
            {
                assert_eq!(usize::from(group.get()) * 2, cells.len());
                cells.extend(voltages);
            }
            cells
        }

        /// Every sensor, as received in one round of 600 ms.
        fn sensors(&mut self) -> Vec<Option<Celsius>> {
            let mut sensors = Vec::new();
            for CellTemperatures {
                group,
                temperatures,
            } in self
                .run(60)
                .into_iter()
                .filter_map(|(_, due)| due.temperatures)
            {
                assert_eq!(usize::from(group.get()) * 4, sensors.len());
                sensors.extend(temperatures);
            }
            sensors
        }
    }

    #[test]
    fn each_message_has_its_own_period() {
        for (step, due) in Bench::new().run(200) {
            assert_eq!(due.extremes.is_some(), step % 10 == 0, "{step}");
            assert_eq!(due.voltages.is_some(), step % 2 == 0, "{step}");
            assert_eq!(due.temperatures.is_some(), step % 20 == 0, "{step}");
        }
    }

    /// Two rounds, so that the second one begins with the first cell again.
    #[test]
    fn every_voltage_is_sent_in_480_ms() {
        let mut bench = Bench::new();
        let expected: Vec<_> = (0..CELLS).map(|n| volts(3_700 + n)).collect();
        for _ in 0..2 {
            assert_eq!(bench.cells(), expected);
        }
    }

    #[test]
    fn every_temperature_is_sent_in_600_ms() {
        let mut bench = Bench::new();
        let expected: Vec<_> = (0..SENSORS).map(|n| degrees(10 + n)).collect();
        for _ in 0..2 {
            assert_eq!(bench.sensors(), expected);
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

        // To the begin of a round of voltages, after 960 ms.
        bench.run(46);
        for (cell, voltage) in bench.cells().into_iter().enumerate() {
            assert_eq!(voltage.is_none(), cell / CELLS_PER_BOARD == 2, "{cell}");
        }
        // To the begin of a round of temperatures, after 1800 ms.
        bench.run(36);
        for (sensor, temperature) in bench.sensors().into_iter().enumerate() {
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
