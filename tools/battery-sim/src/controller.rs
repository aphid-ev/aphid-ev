//! One BMS controller: the application of `bms-control`, and the board
//! around it with the timing of its measurements.

use aphid_can::{Bms, CellVoltage, Celsius, Message, Numbered};
use bms_control::current::RawCurrent;
use bms_control::inputs::{
    BOARDS, BoardReading, CELLS_PER_BOARD, CellReading, MAX_CURRENTS, PackVoltages,
    SENSORS_PER_BOARD, Stored,
};
use bms_control::state_of_charge::ChargeEstimate;
use bms_control::voltages::LeadState;
use bms_control::{BmsController, Config, Inputs, Outputs};
use ecu_core::{Application, Duration, Instant, Milliamperes, SleepStatus};

use crate::bus::{Bus, Sender};
use crate::errors::Errors;
use crate::pack::Pack;
use crate::random::Random;

/// How often the BMS reads its cells.
const CELL_PERIOD: Duration = Duration::from_millis(100);
/// How long a reading takes, from the conversion to the last value.
const CELL_DELAY: Duration = Duration::from_millis(77);
/// Where the amplifier of the shunt clips, in A.
const CLIPPING: f64 = 640.0;

/// What is around a board in one step.
#[derive(Debug, Clone, Copy)]
pub struct Surroundings<'a> {
    pub now: Instant,
    /// The time since the start of the run.
    pub seconds: f64,
    pub pack: &'a Pack,
    /// The current that flows through the pack in A.
    pub current: f64,
    /// On the two sides of the contactors.
    pub voltages: PackVoltages,
    pub config: &'a Config,
    pub errors: &'a Errors,
}

/// What a unit without a supply has lost.
#[derive(Debug, Clone)]
struct Running {
    application: BmsController,
    /// When it started, which is zero on its own clock.
    started: Instant,
    /// Gathered for the next step.
    inputs: Inputs,
    /// The values that are on their way from the cell boards, and the time
    /// of their conversion.
    reading: Option<(Instant, [BoardReading; BOARDS])>,
    outputs: Outputs,
    sender: Sender,
}

/// One BMS controller on its board.
#[derive(Debug, Clone)]
pub struct Controller {
    bms: Bms,
    /// `None` without a supply.
    running: Option<Running>,
    /// What the FRAM holds.
    stored: Stored,
    /// What the counter had when the supply was last lost, in A·s.
    counted_before: f64,
    current_random: Random,
    cell_random: Random,
    temperature_random: Random,
    lost_random: Random,
}

impl Controller {
    /// The controller of `bms` without a supply, with `charge` in its FRAM.
    /// It starts in the first step where it has a supply.
    pub fn new(bms: Bms, seed: u64, charge: Option<ChargeEstimate>) -> Self {
        let stream = |number: u64| {
            let unit = match bms {
                Bms::Front => 10,
                Bms::Rear => 20,
            };
            Random::new(seed, unit + number)
        };
        Self {
            bms,
            running: None,
            stored: Stored {
                output_lead: Some(LeadState::Intact),
                charge,
            },
            counted_before: 0.0,
            current_random: stream(0),
            cell_random: stream(1),
            temperature_random: stream(2),
            lost_random: stream(3),
        }
    }

    /// The outputs of the last step, with every contactor open without a
    /// supply.
    pub fn outputs(&self) -> Outputs {
        self.running
            .as_ref()
            .map_or_else(Outputs::default, |running| running.outputs)
    }

    /// The application, with its own clock at `now`. `None` without a
    /// supply.
    pub fn application(&self, now: Instant) -> Option<(&BmsController, Instant)> {
        self.running
            .as_ref()
            .map(|running| (&running.application, running.clock(now)))
    }

    /// The charge out of the battery in A·s that the application has
    /// counted, over all its restarts.
    pub fn counted(&self) -> f64 {
        self.counted_before + self.running.as_ref().map_or(0.0, Running::counted)
    }

    /// Measures the string `current` of the millisecond with this `index`
    /// in the step with the shunt in its pack. `seconds` is the time since
    /// the start of the run.
    pub fn measure_current(&mut self, index: usize, current: f64, seconds: f64, errors: &Errors) {
        const { assert!(MAX_CURRENTS >= 10) };
        if let Some(running) = &mut self.running {
            let read = if errors.is_shunt_lead_broken(seconds, self.bms) {
                CLIPPING
            } else {
                errors
                    .current(self.bms)
                    .measure(current, &mut self.current_random)
                    .clamp(-CLIPPING, CLIPPING)
            };
            running.inputs.currents[index] = Some(RawCurrent::new(Milliamperes::new(
                (read * 1_000.0).round() as i32,
            )));
        }
    }

    pub fn receive(&mut self, received: Numbered<Message>) {
        if received.message.sender() != self.bms.node()
            && let Some(running) = &mut self.running
        {
            running
                .inputs
                .received
                .receive_aphid_can(received.message, received.counter);
        }
    }

    /// Converts every cell of `pack` while `current` flows. The application
    /// gets the time `converted` with the voltages.
    fn convert(
        &mut self,
        converted: Instant,
        pack: &Pack,
        current: f64,
        errors: &Errors,
    ) -> [BoardReading; BOARDS] {
        let (boards, _) = pack.cells().as_chunks::<CELLS_PER_BOARD>();
        let mut readings = [BoardReading::default(); BOARDS];
        for (reading, cells) in readings.iter_mut().zip(boards) {
            // Each sensor has its part of the cells.
            let sensors = std::array::from_fn(|sensor| {
                let part = CELLS_PER_BOARD / SENSORS_PER_BOARD;
                let cells = &cells[sensor * part..][..part];
                let mean = cells.iter().map(|cell| cell.temperature()).sum::<f64>() / part as f64;
                let read = errors
                    .temperatures
                    .measure(mean, &mut self.temperature_random);
                Celsius::from_degrees(read.round().clamp(-127.0, 127.0) as i8).unwrap_or_default()
            });
            let voltages = std::array::from_fn(|index| {
                let volts = cells[index].voltage(current);
                let read = errors.cells.measure(volts, &mut self.cell_random);
                CellVoltage::from_millivolts((read * 1_000.0).round() as u16)
                    .unwrap_or(CellVoltage::MAX)
            });
            if !self.lost_random.chance(errors.lost_readings) {
                *reading = BoardReading {
                    cells: Some(CellReading {
                        converted,
                        voltages,
                    }),
                    temperatures: Some(sensors),
                };
            }
        }
        readings
    }

    /// Runs one step with what is around the board now, and sends on `bus`.
    pub fn step(&mut self, surroundings: &Surroundings, bus: &mut Bus) {
        let Surroundings {
            now,
            seconds,
            pack,
            current,
            voltages,
            config,
            errors,
        } = *surroundings;
        if errors.is_down(seconds, self.bms) {
            self.counted_before = self.counted();
            self.running = None;
            return;
        }
        // Taken out, so that the conversion can use the random numbers.
        let mut running = self
            .running
            .take()
            .unwrap_or_else(|| Running::new(now, self.bms, self.stored));

        if let Some((_, boards)) = running
            .reading
            .take_if(|(converted, _)| now - *converted >= CELL_DELAY)
        {
            let answers = errors.boards(seconds, self.bms);
            for ((input, reading), answers) in
                running.inputs.boards.iter_mut().zip(boards).zip(answers)
            {
                if answers {
                    *input = reading;
                }
            }
        }
        if running
            .clock(now)
            .as_millis()
            .is_multiple_of(CELL_PERIOD.as_millis())
        {
            running.reading = Some((now, self.convert(running.clock(now), pack, current, errors)));
        }

        running.step(now, voltages, config);
        self.stored = Stored {
            output_lead: running.outputs.output_lead,
            charge: running
                .application
                .estimate()
                .copied()
                .or(self.stored.charge),
        };
        running.send(self.bms, bus);
        self.running = Some(running);
    }
}

impl Running {
    fn new(now: Instant, bms: Bms, stored: Stored) -> Self {
        Self {
            application: BmsController::new(Instant::ZERO, bms, stored),
            started: now,
            inputs: Inputs::default(),
            reading: None,
            outputs: Outputs::default(),
            sender: Sender::default(),
        }
    }

    /// The charge in A·s since the start.
    fn counted(&self) -> f64 {
        self.application.charge().as_microampere_seconds() as f64 / 1.0e6
    }

    /// The time since the start, which is what the application gets.
    fn clock(&self, now: Instant) -> Instant {
        Instant::ZERO + (now - self.started)
    }

    fn step(&mut self, now: Instant, voltages: PackVoltages, config: &Config) {
        let inputs = Inputs {
            voltages,
            // The simulated contactors always do what the outputs say.
            contacts: self
                .outputs
                .read_contacts
                .then(|| self.outputs.contactors.into()),
            safe_power: true,
            ..std::mem::take(&mut self.inputs)
        };
        self.outputs = self.application.step(self.clock(now), &inputs, config);
    }

    fn send(&mut self, bms: Bms, bus: &mut Bus) {
        if self.outputs.sleep != SleepStatus::Awake {
            return;
        }
        let Outputs {
            status,
            measurements,
            cell_extremes,
            cell_voltages,
            cell_temperatures,
            ..
        } = self.outputs;
        self.sender.send(bus, Message::BmsStatus(bms, status));
        self.sender
            .send(bus, Message::BmsMeasurements(bms, measurements));
        if let Some(extremes) = cell_extremes {
            self.sender.send(bus, Message::CellExtremes(bms, extremes));
        }
        if let Some(voltages) = cell_voltages {
            self.sender.send(bus, Message::CellVoltages(bms, voltages));
        }
        if let Some(temperatures) = cell_temperatures {
            self.sender
                .send(bus, Message::CellTemperatures(bms, temperatures));
        }
    }
}
