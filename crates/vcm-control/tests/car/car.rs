//! The car around the VCM: a simulated monitor, inverter and two simulated BMS
//! controllers. Each answers as its wiki page says.

use can2::{
    AliveCounter, BlockReason, BmsMeasurements, BmsState, BmsStatus, ContactorCommand, Contactors,
    CurrentLimit, Numbered, OpenReason, PackVoltage, StringCurrent,
};
use ecu_core::{Application, Fraction, Instant, Millivolts};
use ev_can::InverterStatus;
use vcm_common::high_side::Channels;
use vcm_common::link::{
    Accelerator, Link, MainState, MainToMonitor, MonitorFault, MonitorState, MonitorToMain,
};
use vcm_control::contactors::State;
use vcm_control::inputs::ReceivedBms;
use vcm_control::outputs::Pins;
use vcm_control::{Config, Fault, Faults, Inputs, Outputs, Vcm};

/// The voltage of each pack in mV.
pub const PACK: u32 = 180_000;
/// A BMS follows the commands this long after wake.
pub const BMS_START: u32 = 150;
/// When a BMS reads the auxiliary contacts after a change of a main output.
pub const CONTACT_READING: u32 = 40;
/// How many steps a contactor conducts after its output has gone off. Three
/// times the 10 ms of the datasheet, to have a margin.
pub const RELEASE_STEPS: usize = 3;

pub const FRONT: usize = 0;
pub const REAR: usize = 1;

/// One pack with its contactors and its BMS.
#[derive(Debug, Clone, Default)]
pub struct Pack {
    /// Contactors that conduct whatever the coil does.
    pub welded: Contactors,
    /// The auxiliary contacts read open.
    pub contact_lead_broken: bool,
    /// The parameter for contactors without auxiliary contacts is set.
    pub has_no_contacts: bool,
    /// The BMS reports `V_out` as unknown.
    pub output_unknown: bool,
    /// Taken from `V_out` in mV.
    pub output_drop: u32,
    /// Sends nothing.
    pub silent: bool,
    /// Taken from the discharge and the charge limit of 200 A, in 0.1 A.
    pub limit_drop: [u16; 2],
    pub state: Option<BmsState>,
    pub open_request: Option<OpenReason>,
    pub stack_voltage_fault: bool,
    /// The BMS sees safe power whatever the monitor does.
    pub safe_power_stuck: bool,

    pub outputs: Contactors,
    /// The outputs of the last steps, the newest first.
    pub before: [Contactors; RELEASE_STEPS],
    pub conducting: Contactors,
    pub contact_mismatch: bool,
    pub changed: u32,
}

impl Pack {
    /// Drives the outputs. A contactor closes at once and opens late, which is
    /// the worst case for an overlap.
    pub fn drive(&mut self, now: u32, outputs: Contactors) {
        let before = std::mem::replace(&mut self.outputs, outputs);
        if (before.negative, before.positive) != (outputs.negative, outputs.positive) {
            self.changed = now;
        }
        let conducts = |contactor: fn(&Contactors) -> bool| {
            contactor(&outputs) || contactor(&self.welded) || self.before.iter().any(contactor)
        };
        self.conducting = Contactors {
            negative: conducts(|contactors| contactors.negative),
            positive: conducts(|contactors| contactors.positive),
            precharge: conducts(|contactors| contactors.precharge),
        };
        self.before.rotate_right(1);
        self.before[0] = outputs;
        if now - self.changed == CONTACT_READING {
            let contact = |conducting: bool| conducting && !self.contact_lead_broken;
            self.contact_mismatch = !self.has_no_contacts
                && (contact(self.conducting.negative) != outputs.negative
                    || contact(self.conducting.positive) != outputs.positive);
        }
    }

    pub fn has_positive_path(&self) -> bool {
        self.conducting.positive || self.conducting.precharge
    }
}

/// The voltage of the proximity pilot at the ADC pin with no cable, in mV.
pub const NO_CABLE: u32 = 3_000;

/// Where the driver holds the gear lever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lever {
    Rest,
    /// Toward D.
    Pulled,
    /// Toward R.
    Pushed,
}

/// The car around the VCM. Every message takes one step.
pub struct Car {
    pub now: u32,
    pub vcm: Vcm,
    pub config: Config,
    pub key: bool,
    /// The key is in START.
    pub start: bool,
    pub brake: bool,
    pub lever: Lever,
    /// The travel of the pedal in %.
    pub pedal: u16,
    /// Whether the home switch reads as closed. `None` while it follows the
    /// pedal.
    pub home_switch: Option<bool>,
    /// ACCEL 1 and ACCEL 2 at the sensor in mV. `None` while they follow the
    /// pedal.
    pub signals: Option<[u32; 2]>,
    pub rpm: Option<i16>,
    pub interlock: bool,
    /// The voltage of the proximity pilot at the ADC pin in mV.
    pub proximity: u32,
    /// The wire of ACCEL 1 is open.
    pub accelerator_open: bool,
    pub packs: [Pack; 2],
    /// The voltage of the DC link in mV.
    pub link: u32,
    /// The part of the link voltage in % that stays after 10 ms with the
    /// contactors open.
    pub link_decay: u32,
    /// The HV bus is shorted.
    pub short: bool,
    /// Added to `V_link` in mV.
    pub link_error: i32,
    pub inverter_silent: bool,
    /// The string current in 0.1 A while closed.
    pub current: i16,
    /// When the monitor's application starts. Until then it sends and
    /// receives nothing.
    pub monitor_start: u32,
    /// The monitor does not switch safe power on.
    pub monitor_refuses: bool,
    /// The monitor has found this fault and asks for a stop.
    pub monitor_fault: Option<MonitorFault>,
    /// What the sense pin of high-side chip 1 reads for each output.
    pub high_side_sense: Channels<Millivolts>,

    pub monitor: Link<MainToMonitor>,
    pub to_monitor: Option<MainToMonitor>,
    pub safe_power: bool,
    /// What the BMS controllers see of it, a step later.
    pub seen_safe_power: bool,
    pub command: ContactorCommand,
    pub outputs: Outputs,
    pub counter: AliveCounter,
    /// Each change of the command, with its time.
    pub log: Vec<(u32, ContactorCommand)>,
}

impl Car {
    /// A car that wakes with the key in RUN.
    pub fn new() -> Self {
        Self {
            now: 0,
            vcm: Vcm::new(Instant::ZERO),
            config: Config::default(),
            key: true,
            start: false,
            brake: false,
            lever: Lever::Rest,
            pedal: 0,
            home_switch: None,
            signals: None,
            rpm: Some(0),
            interlock: true,
            proximity: NO_CABLE,
            accelerator_open: false,
            packs: Default::default(),
            link: 0,
            link_decay: 90,
            short: false,
            link_error: 0,
            inverter_silent: false,
            current: 0,
            monitor_start: 0,
            monitor_refuses: false,
            monitor_fault: None,
            high_side_sense: Channels::default(),
            monitor: Link::new(Instant::ZERO, None),
            to_monitor: None,
            safe_power: false,
            seen_safe_power: false,
            command: ContactorCommand::default(),
            outputs: Outputs::default(),
            counter: AliveCounter::default(),
            log: Vec::new(),
        }
    }

    /// Lets the current flow with the contactors as they are now.
    ///
    /// # Panics
    ///
    /// When the packs connect to a DC link that has not been charged. The
    /// inrush current would weld the contactors.
    pub fn flow(&mut self) {
        let [front, rear] = &self.packs;
        let string = front.conducting.negative && rear.conducting.is_closed();
        let target = 2 * PACK;
        if string && front.conducting.positive {
            assert!(
                target.abs_diff(self.link) <= 25_000,
                "inrush at {} ms with {} mV on the link",
                self.now,
                self.link
            );
            self.link = target;
        } else if string && front.conducting.precharge {
            // 10 ohm and 1 mF have a time constant of one step.
            self.link += (target - self.link) * 63 / 100;
        } else {
            self.link = self.link * self.link_decay / 100;
        }
        if self.short {
            self.link = 0;
        }
    }

    /// `V_out` of both packs in mV.
    pub fn outputs(&self) -> [u32; 2] {
        let [front, rear] = &self.packs;
        let front_closed = front.conducting.negative && front.conducting.positive;
        let rear_closed = rear.conducting.is_closed();
        match (front_closed, rear_closed) {
            (true, true) => [PACK, PACK],
            (true, false) => [PACK, self.link.saturating_sub(PACK)],
            // With no circuit outside, the precharge contactor connects the
            // pack to its terminals.
            (false, false) if front.conducting.negative && front.has_positive_path() => [PACK, 0],
            (false, true) => [self.link.saturating_sub(PACK), PACK],
            (false, false) => [self.link / 2, self.link / 2],
        }
    }

    pub fn received(&self, index: usize) -> ReceivedBms {
        let pack = &self.packs[index];
        if pack.silent {
            return ReceivedBms::default();
        }
        let started = self.now >= BMS_START;
        let state = match pack.state {
            Some(state) => state,
            None if started => BmsState::Following,
            None => BmsState::Blocked(BlockReason::Started),
        };
        let output = self.outputs()[index].saturating_sub(pack.output_drop);
        let current = if self.packs.iter().all(|pack| pack.conducting.is_closed()) {
            self.current
        } else {
            0
        };
        let limit = |drop| CurrentLimit::from_deciamperes(2_000 - drop).unwrap();
        let counter = self.counter;
        ReceivedBms {
            status: Some(Numbered {
                message: BmsStatus {
                    state,
                    contactors: pack.outputs,
                    safe_power: self.seen_safe_power || pack.safe_power_stuck,
                    stack_voltage_fault: pack.stack_voltage_fault || !started,
                    contact_mismatch: pack.contact_mismatch || !started,
                    open_request: pack.open_request,
                    discharge_limit: limit(pack.limit_drop[0]),
                    charge_limit: limit(pack.limit_drop[1]),
                    ..BmsStatus::default()
                },
                counter,
            }),
            measurements: Some(Numbered {
                message: BmsMeasurements {
                    stack: Some(Millivolts::new(PACK).into()),
                    output: (!pack.output_unknown)
                        .then(|| PackVoltage::from(Millivolts::new(output))),
                    current: StringCurrent::from_deciamperes(current),
                },
                counter,
            }),
        }
    }

    /// One step of 10 ms.
    pub fn step(&mut self) {
        let now = Instant::from_millis(self.now);
        self.counter = self.counter.next();

        for (pack, bms) in self
            .packs
            .iter_mut()
            .zip([can2::Bms::Front, can2::Bms::Rear])
        {
            let follows = matches!(pack.state, None | Some(BmsState::Following));
            let outputs = if follows && self.safe_power && self.now >= BMS_START {
                self.command.contactors(bms)
            } else {
                Contactors::OPEN
            };
            pack.drive(self.now, outputs);
        }
        self.flow();

        let mut inputs = Inputs::default();
        inputs.switches.ign = self.key;
        inputs.switches.interlock = self.interlock;
        inputs.switches.crank = self.start;
        inputs.switches.brake1 = self.brake;
        inputs.switches.brake2 = self.brake;
        inputs.switches.d1 = self.lever == Lever::Pulled;
        inputs.switches.d2 = self.lever != Lever::Pulled;
        inputs.switches.r1 = self.lever == Lever::Pushed;
        inputs.switches.r2 = self.lever != Lever::Pushed;
        // The switch to ground is open while the pedal is pressed.
        inputs.switches.pedal_home = !self.home_switch.unwrap_or(self.pedal == 0);
        let supply = Millivolts::new(5_000);
        let signal1 = supply
            * self
                .config
                .pedal
                .signal_at(Fraction::from_percent(self.pedal));
        let [signal1, signal2] = self.signals.map_or([signal1, supply - signal1], |signals| {
            signals.map(Millivolts::new)
        });
        let accelerator = Accelerator {
            signal1,
            signal2,
            supply,
        }
        .at_pins();
        inputs.analog.accel1 = if self.accelerator_open {
            Millivolts::ZERO
        } else {
            accelerator.signal1
        };
        inputs.analog.accel2 = accelerator.signal2;
        inputs.analog.accel_supply = accelerator.supply;
        inputs.analog.pp = Millivolts::new(self.proximity);
        inputs.analog.high_side_sense = *self.high_side_sense.get(self.outputs.high_side_select);
        inputs.received.front_bms = self.received(FRONT);
        inputs.received.rear_bms = self.received(REAR);
        if !self.inverter_silent {
            inputs.received.inverter_status = Some(InverterStatus {
                dc_link: Millivolts::new(self.link.saturating_add_signed(self.link_error)),
                rpm: self.rpm,
                ..InverterStatus::default()
            });
        }
        self.seen_safe_power = self.safe_power;
        if self.now >= self.monitor_start {
            if let Some(message) = self.to_monitor {
                self.monitor.receive(now, message);
                self.safe_power =
                    message.safe_power_request && self.interlock && !self.monitor_refuses;
            }
            inputs.received.monitor = Some(MonitorToMain {
                header: self.monitor.send(),
                state: match (self.monitor_fault, self.safe_power) {
                    (Some(fault), true) => MonitorState::Stopping(fault),
                    (Some(fault), false) => MonitorState::Fault(fault),
                    (None, true) => MonitorState::Active,
                    (None, false) => MonitorState::Init,
                },
                safe_power: self.safe_power,
                ..MonitorToMain::default()
            });
        }

        let outputs = self.vcm.step(now, &inputs, &self.config);
        self.to_monitor = Some(outputs.monitor);
        if outputs.contactors != self.command {
            self.log.push((self.now, outputs.contactors));
        }
        self.command = outputs.contactors;
        self.outputs = outputs;
        self.now += 10;
    }

    pub fn run(&mut self, millis: u32) {
        for _ in 0..millis / 10 {
            self.step();
        }
    }

    /// Runs until the sequence is in `state`, and gives the time.
    pub fn run_to(&mut self, state: impl Fn(State) -> bool) -> u32 {
        for _ in 0..10_000 {
            self.step();
            if state(self.vcm.contactor_state()) {
                return self.now - 10;
            }
        }
        panic!(
            "it stays in {:?} with {:?}",
            self.vcm.contactor_state(),
            self.vcm.faults()
        );
    }

    /// A car with the contactors closed for a second.
    pub fn closed() -> Self {
        let mut car = Self::new();
        car.run_to(|state| state == State::Closed);
        car.run(1_000);
        assert!(car.vcm.faults().is_empty());
        car
    }

    /// Runs a car that fails to close, and checks that it stays open with
    /// only `fault`.
    pub fn assert_no_close(mut self, fault: Fault) {
        self.run_to(|state| state == State::Fault);
        assert_eq!(self.vcm.faults(), Faults::only(fault));
        self.assert_stays_open();
    }

    pub fn assert_stays_open(&mut self) {
        self.log.clear();
        self.run(1_000);
        self.key = false;
        self.run(1_000);
        self.key = true;
        self.run(60_000);
        assert_eq!(self.log, []);
        assert!(self.command.is_open());
        assert!(!self.to_monitor.unwrap().safe_power_request);
    }

    /// Whether the front pack is connected, or will be in the next step.
    pub fn is_front_connected(&self) -> bool {
        self.packs[FRONT].conducting.is_closed() || self.command.front.is_closed()
    }

    /// Whether the last step commanded every contactor open.
    pub fn is_open(&self) -> bool {
        self.command.is_open()
    }

    /// A car in ready mode with the brake applied.
    pub fn ready() -> Self {
        let mut car = Self::closed();
        car.start = true;
        car.brake = true;
        car.step();
        car.start = false;
        assert_eq!(car.state(), MainState::Ready);
        car
    }

    /// A car with the lever moved once from neutral, and the brake released.
    pub fn driving(lever: Lever) -> Self {
        let mut car = Self::ready();
        car.shift(lever);
        car.brake = false;
        car.step();
        assert_eq!(car.state(), MainState::Drive);
        car
    }

    /// Moves the gear lever and lets it spring back.
    pub fn shift(&mut self, lever: Lever) {
        self.lever = lever;
        self.step();
        self.lever = Lever::Rest;
        self.step();
    }

    /// The operating state that the VCM tells the monitor.
    pub fn state(&self) -> MainState {
        self.outputs.monitor.state
    }

    /// The torque request in mNm.
    pub fn torque(&self) -> i32 {
        self.outputs.ev_can.torque_request.torque.get()
    }

    /// Whether the VCM holds its own supply, with the EV and fan relays on.
    /// Every output is off otherwise.
    pub fn is_powered(&self) -> bool {
        let pins = self.outputs.pins;
        if pins.keep_alive {
            assert!(pins.ev_ctrl && pins.fan_ctrl);
        } else {
            assert_eq!(pins, Pins::default());
        }
        pins.keep_alive
    }
}
