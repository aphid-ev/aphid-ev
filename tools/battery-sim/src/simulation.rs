//! The battery, the two BMS controllers, the VCM and the car together.

use bms_control::Config;
use bms_control::inputs::{BOARDS, CELLS_PER_BOARD, PackVoltages};
use bms_control::state_of_charge::{CellEstimate, ChargeEstimate};
use can2::{Bms, CellVoltage};
use ecu_core::{Duration, Instant, Millivolts};

use crate::bus::Bus;
use crate::controller::{Controller, Surroundings};
use crate::errors::Errors;
use crate::load::{Load, Profile};
use crate::pack::{Pack, Spread};
use crate::random::Random;
use crate::report::Report;
use crate::vcm::Vcm;

/// The step of the applications, and of the simulation.
const STEP: Duration = Duration::from_millis(10);
const STEPS_PER_SECOND: u32 = 100;
/// The currents that each BMS measures in one step.
const CURRENTS_PER_STEP: u32 = 10;

/// The precharge resistor in Ω.
const PRECHARGE_RESISTANCE: f64 = 10.0;
/// The capacitance of the DC link in F. An assumption, because it has not
/// been measured.
const LINK_CAPACITANCE: f64 = 1.0e-3;

/// How a run starts, and what goes wrong in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    /// Two runs with the same seed and scenario are the same.
    pub seed: u64,
    pub profile: Profile,
    /// The mean state of charge of the cells in the rear pack at the start, from
    /// 0 to 1. The front pack has the same without a `front_excess`.
    pub charge: f64,
    /// How much more charge the front pack has than the rear one, from -1 to 1.
    /// Negative when the rear pack has more.
    pub front_excess: f64,
    /// The mean resistance of the cells, as a part of the nominal one.
    pub resistance: f64,
    /// Of the cells at the start, and of the air, in °C.
    pub temperature: f64,
    pub spread: Spread,
    /// How much too high the state of charge in the FRAM of each BMS is, from
    /// -1 to 1. `None` for a blank FRAM.
    pub stored_error: Option<f64>,
    pub errors: Errors,
    /// The parameters of both BMS controllers.
    pub config: Config,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            seed: 1,
            profile: Profile::Drive,
            charge: 0.8,
            front_excess: 0.0,
            resistance: 1.0,
            temperature: 20.0,
            spread: Spread::default(),
            stored_error: None,
            errors: Errors::default(),
            config: Config::default(),
        }
    }
}

/// A run of a [`Scenario`].
#[derive(Debug, Clone)]
pub struct Simulation {
    scenario: Scenario,
    now: Instant,
    packs: [Pack; 2],
    controllers: [Controller; 2],
    vcm: Vcm,
    bus: Bus,
    load: Load,
    /// When the profile of the load began, in seconds.
    load_start: f64,
    /// The voltage of the DC link.
    link: f64,
    /// The mean string current of the last step.
    current: f64,
    delivered: f64,
}

impl Simulation {
    pub fn new(scenario: Scenario) -> Self {
        let seed = scenario.seed;
        let pack = |stream, excess| {
            Pack::new(
                scenario.charge + excess,
                scenario.resistance,
                scenario.temperature,
                scenario.spread,
                &mut Random::new(seed, stream),
            )
        };
        let packs = [pack(0, scenario.front_excess), pack(1, 0.0)];
        let controller = |bms| {
            let stored = scenario
                .stored_error
                .and_then(|error| Self::stored(&packs[Self::index(bms)], error));
            Controller::new(bms, seed, stored)
        };
        Self {
            now: Instant::ZERO,
            controllers: [Bms::Front, Bms::Rear].map(controller),
            packs,
            vcm: Vcm::new(Instant::ZERO),
            bus: Bus::new(Random::new(seed, 2)),
            load: Load::new(scenario.profile),
            load_start: 0.0,
            link: 0.0,
            current: 0.0,
            delivered: 0.0,
            scenario,
        }
    }

    /// The estimate that a BMS stored after a long drive, wrong by `error`.
    fn stored(pack: &Pack, error: f64) -> Option<ChargeEstimate> {
        let (boards, _) = pack.cells().as_chunks::<CELLS_PER_BOARD>();
        let mut cells = [[CellEstimate::new(0.0, 0.0)?; CELLS_PER_BOARD]; BOARDS];
        for (estimate, cell) in cells.iter_mut().flatten().zip(boards.iter().flatten()) {
            let charge = (cell.charge() + error).clamp(0.0, 1.0);
            *estimate = CellEstimate::new(charge as f32, 1.0e-6)?;
        }
        ChargeEstimate::new(cells, 0.0)
    }

    const fn index(bms: Bms) -> usize {
        match bms {
            Bms::Front => 0,
            Bms::Rear => 1,
        }
    }

    pub fn now(&self) -> Instant {
        self.now
    }

    /// The time since the start of the run.
    pub fn seconds(&self) -> f64 {
        f64::from(self.now.as_millis()) / 1_000.0
    }

    pub fn pack(&self, bms: Bms) -> &Pack {
        &self.packs[Self::index(bms)]
    }

    /// To change an error during the run.
    pub fn errors_mut(&mut self) -> &mut Errors {
        &mut self.scenario.errors
    }

    pub fn controller(&self, bms: Bms) -> &Controller {
        &self.controllers[Self::index(bms)]
    }

    /// The true mean string current of the last step in A.
    pub fn current(&self) -> f64 {
        self.current
    }

    /// The true charge in A·s that has gone through the string, positive out
    /// of the battery.
    pub fn delivered(&self) -> f64 {
        self.delivered
    }

    /// The largest error of the state of charge that a BMS has for any cell,
    /// from 0 to 1. A BMS without an estimate counts as a whole.
    pub fn charge_error(&self) -> f64 {
        let error = |(controller, pack): (&Controller, &Pack)| {
            let estimate = controller
                .application(self.now)
                .and_then(|(application, _)| application.estimate());
            let Some(estimate) = estimate else {
                return 1.0;
            };
            estimate
                .cells()
                .iter()
                .flatten()
                .zip(pack.cells())
                .map(|(estimate, cell)| (f64::from(estimate.charge()) - cell.charge()).abs())
                .fold(0.0, f64::max)
        };
        self.controllers
            .iter()
            .zip(&self.packs)
            .map(error)
            .fold(0.0, f64::max)
    }

    /// Whether the contactors are closed and the car can take current.
    pub fn is_connected(&self) -> bool {
        self.vcm.is_closed()
            && self
                .controllers
                .iter()
                .all(|bms| bms.outputs().contactors.is_closed())
    }

    /// Changes what the car does from now on.
    pub fn set_profile(&mut self, profile: Profile) {
        self.load.set_profile(profile);
        self.load_start = self.seconds();
    }

    /// Runs for `seconds`.
    pub fn run(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.run_second();
        }
    }

    /// Runs for `seconds`, and gives `each` a report after every one.
    pub fn run_with<E>(
        &mut self,
        seconds: u32,
        mut each: impl FnMut(Report) -> Result<(), E>,
    ) -> Result<(), E> {
        for _ in 0..seconds {
            self.run_second();
            each(Report::new(self))?;
        }
        Ok(())
    }

    fn run_second(&mut self) {
        for _ in 0..STEPS_PER_SECOND {
            self.step();
        }
        for pack in &mut self.packs {
            pack.exchange_heat(self.scenario.temperature, 1.0);
        }
    }

    /// Runs one step of 10 ms: first the current flows, and then every unit
    /// runs with what it measured and received.
    pub fn step(&mut self) {
        self.flow();
        self.now = self.now + STEP;
        let seconds = self.seconds();
        let errors = &self.scenario.errors;

        let lost = if errors.is_bus_silent(seconds) {
            1.0
        } else {
            errors.lost_messages
        };
        for message in self.bus.deliver(lost) {
            self.vcm.receive(self.now, message);
            for controller in &mut self.controllers {
                controller.receive(message);
            }
        }

        self.vcm
            .step(self.now, self.balancing_target(), &mut self.bus);
        let voltages = self.voltages();
        for ((controller, pack), voltages) in
            self.controllers.iter_mut().zip(&self.packs).zip(voltages)
        {
            let surroundings = Surroundings {
                now: self.now,
                seconds,
                pack,
                current: self.current,
                voltages,
                config: &self.scenario.config,
                errors,
            };
            controller.step(&surroundings, &mut self.bus);
        }
        for (pack, controller) in self.packs.iter_mut().zip(&self.controllers) {
            pack.balance(controller.outputs().balancing);
        }
    }

    /// The lowest cell voltage that the BMS controllers have measured, while
    /// the charge cable is connected. The controllers do not send it yet, so
    /// the VCM gets it without a message.
    fn balancing_target(&self) -> Option<CellVoltage> {
        if !self.load.is_charging() {
            return None;
        }
        let lowest = |controller: &Controller| {
            let (application, now) = controller.application(self.now)?;
            let (lowest, _) = application.measurements().voltage_range(now)?;
            Some(lowest)
        };
        let [front, rear] = self.controllers.each_ref().map(lowest);
        Some(front?.min(rear?))
    }

    /// Lets the current of one step flow through the string.
    fn flow(&mut self) {
        let [front, rear] = self
            .controllers
            .each_ref()
            .map(|bms| bms.outputs().contactors);
        let battery: f64 = self.packs.iter().map(|p| p.voltage(self.current)).sum();
        let connected = self.is_connected();
        let precharging = rear.is_closed() && front.negative && front.precharge && !front.positive;
        let seconds = self.seconds();
        let start = seconds - self.load_start;
        let limits = self.vcm.limits(self.now);
        if !connected {
            self.load.disconnect();
        }

        let mut sum = 0.0;
        for index in 0..CURRENTS_PER_STEP {
            let current = if connected {
                self.load
                    .follow(start + f64::from(index) / 1_000.0, limits, 1.0e-3)
            } else if precharging {
                (battery - self.link) / PRECHARGE_RESISTANCE
            } else {
                0.0
            };
            if precharging {
                self.link += current * 1.0e-3 / LINK_CAPACITANCE;
            }
            for controller in &mut self.controllers {
                controller.measure_current(index as usize, current, seconds, &self.scenario.errors);
            }
            sum += current;
        }
        if front.is_closed() && rear.is_closed() {
            self.link = battery;
        } else if !precharging {
            // The inverter discharges it.
            self.link = 0.0;
        }

        self.current = sum / f64::from(CURRENTS_PER_STEP);
        let step = f64::from(STEP.as_millis()) / 1_000.0;
        self.delivered += self.current * step;
        for pack in &mut self.packs {
            pack.advance(self.current, step);
        }
        let [front, rear] = self.packs.each_ref().map(|p| p.voltage_range(self.current));
        self.load.update((front.0.min(rear.0), front.1.max(rear.1)));
    }

    /// What each BMS measures on the two sides of its contactors.
    fn voltages(&self) -> [PackVoltages; 2] {
        // A negative voltage reads 0 V, which is what `as` gives.
        let millivolts = |volts: f64| Some(Millivolts::new((volts * 1_000.0).round() as u32));
        let [front, rear] = self.packs.each_ref().map(|p| p.voltage(self.current));
        let [front_closed, rear_closed] = self
            .controllers
            .each_ref()
            .map(|bms| bms.outputs().contactors.is_closed());

        [
            PackVoltages {
                stack: millivolts(front),
                // Before the front pack closes, the rear one and the DC link
                // are across its terminals.
                output: millivolts(match (front_closed, rear_closed) {
                    (true, _) => front,
                    (false, true) => self.link - rear,
                    (false, false) => 0.0,
                }),
            },
            PackVoltages {
                stack: millivolts(rear),
                output: millivolts(if rear_closed { rear } else { 0.0 }),
            },
        ]
    }
}
