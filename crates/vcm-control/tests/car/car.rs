//! The car around the main application. The supervisor is the real
//! `vcm-supervision`, and each simulated pack follows the contactor commands
//! with the real rules of `bms-control`. The inverter is simulated. All of them
//! exchange the encoded bytes of the serial link and the two CAN buses.

use aphid_can::{
    AliveCounter, Bms, BmsMeasurements, BmsState, BmsStatus, ContactorCommand, Contactors,
    CurrentLimit, FaultReport, FaultStatus, Numbered, OpenReason, PackVoltage, StringCurrent,
};
use bms_control::contactors::{Conditions, ContactorControl};
use bms_control::inputs::PackVoltages;
use bms_control::measurements::Freshness;
use bms_control::protection::{CURRENT_TRIP_DELAY, OPEN_TIMEOUT, TRIP_CURRENT};
use boot_protocol::{Command, Frame as BootFrame, SemVer};
use ecu_core::{Application, Debounce, Duration, Fraction, Instant, Milliamperes, Millivolts};
use ev_can::{INVERTER_DIAGNOSTIC_ANSWER_ID, INVERTER_DIAGNOSTIC_REQUEST_ID, INVERTER_STATUS_ID};
use parameters::{Answer, NodeId, Request};
use vcm_common::high_side::Channels;
use vcm_common::link::{
    Accelerator, MainState, MainToSupervisor, MainToSupervisorDecoder, Message, SupervisorState,
    SupervisorToMain, SupervisorToMainDecoder,
};
use vcm_common::power::{B_PLUS_DIVIDER, SAFE_POWER_DIVIDER};
use vcm_control::contactors::State;
use vcm_control::inputs::Received;
use vcm_control::outputs::Pins;
use vcm_control::service::Bus;
use vcm_control::{Config, Fault, Faults, Inputs, Outputs, Settings, Vcm};
use vcm_supervision::Supervisor;

use crate::common::memory::{Memory, VERSION};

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

/// The motor speed at about 27 km/h.
pub const CRUISE: i16 = 2_000;

/// How far ACCEL 1 is above its rest position when the home switch opens, as a
/// share of the supply. This is 1° of the lever, the least that the
/// `accelerator` wiki page allows.
const HOME_SWITCH_OPENS: Fraction = Fraction::from_hundredths_of_percent(89);

/// An encoded CAN frame: its ID and its data.
type Frame = (u16, Vec<u8>);

/// One pack with its contactors and its BMS.
#[derive(Debug, Clone)]
pub struct Pack {
    bms: Bms,
    /// The rules of the real BMS for the contactors.
    pub control: ContactorControl,
    short_circuit: Debounce,
    open_overdue: Debounce,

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
    /// The BMS is in this state whatever it is told. It starts again when this
    /// is `None`.
    pub state: Option<BmsState>,
    pub open_request: Option<OpenReason>,
    pub stack_voltage_fault: bool,
    /// The BMS sees safe power whatever the supervisor does.
    pub safe_power_stuck: bool,

    pub outputs: Contactors,
    /// The outputs of the last steps, the newest first.
    pub before: [Contactors; RELEASE_STEPS],
    pub conducting: Contactors,
    pub contact_mismatch: bool,
    pub changed: u32,
}

/// What a BMS sees in one step.
#[derive(Debug, Clone, Copy)]
pub struct PackInputs {
    command: Option<Numbered<ContactorCommand>>,
    safe_power: bool,
    /// Across the terminals of the pack, in mV.
    output: u32,
    /// In 0.1 A.
    current: i16,
}

impl Pack {
    pub fn new(bms: Bms) -> Self {
        Self {
            bms,
            control: ContactorControl::new(Instant::ZERO, bms),
            short_circuit: Debounce::new(false, CURRENT_TRIP_DELAY, Duration::ZERO),
            open_overdue: Debounce::new(false, OPEN_TIMEOUT, Duration::ZERO),
            welded: Contactors::OPEN,
            contact_lead_broken: false,
            has_no_contacts: false,
            output_unknown: false,
            output_drop: 0,
            silent: false,
            limit_drop: [0; 2],
            state: None,
            open_request: None,
            stack_voltage_fault: false,
            safe_power_stuck: false,
            outputs: Contactors::OPEN,
            before: [Contactors::OPEN; RELEASE_STEPS],
            conducting: Contactors::OPEN,
            contact_mismatch: false,
            changed: 0,
        }
    }

    /// The BMS starts again, as after its watchdog.
    pub fn reset(&mut self, now: u32) {
        self.control = ContactorControl::new(Instant::from_millis(now), self.bms);
    }

    pub fn state(&self) -> BmsState {
        self.state.unwrap_or(self.control.state())
    }

    /// `V_out` as the BMS measures it. `None` while it is unknown.
    fn measured_output(&self, output: u32) -> Option<Millivolts> {
        (!self.output_unknown).then(|| Millivolts::new(output.saturating_sub(self.output_drop)))
    }

    /// One step of the BMS.
    pub fn step(&mut self, millis: u32, inputs: &PackInputs) {
        let now = Instant::from_millis(millis);
        let current = Milliamperes::from(StringCurrent::from_deciamperes(inputs.current).unwrap());
        let conditions = Conditions {
            safe_power: inputs.safe_power || self.safe_power_stuck,
            measurements: if millis >= BMS_START {
                Freshness::Valid
            } else {
                Freshness::Invalid
            },
            voltages: PackVoltages {
                stack: Some(Millivolts::new(PACK)),
                output: self.measured_output(inputs.output),
            },
            short_circuit: self.short_circuit.update(
                now,
                current.get().unsigned_abs() > TRIP_CURRENT.default.get().unsigned_abs(),
            ),
            open_overdue: self.open_overdue.update(now, self.open_request.is_some()),
        };
        let outputs = self.control.step(now, inputs.command, conditions);
        if self.state.is_some() {
            self.reset(millis);
            self.drive(millis, Contactors::OPEN);
        } else {
            self.drive(millis, outputs);
        }
    }

    /// The fast status that the BMS sends after its step.
    fn frames(&self, millis: u32, inputs: &PackInputs, counter: AliveCounter) -> Vec<Frame> {
        if self.silent {
            return Vec::new();
        }
        let started = millis >= BMS_START;
        let limit = |drop| CurrentLimit::from_deciamperes(2_000 - drop).unwrap();
        let status = BmsStatus {
            state: self.state(),
            contactors: self.outputs,
            safe_power: inputs.safe_power || self.safe_power_stuck,
            stack_voltage_fault: self.stack_voltage_fault || !started,
            contact_mismatch: self.contact_mismatch || !started,
            open_request: self.open_request,
            discharge_limit: limit(self.limit_drop[0]),
            charge_limit: limit(self.limit_drop[1]),
            ..BmsStatus::default()
        };
        let measurements = BmsMeasurements {
            stack: Some(Millivolts::new(PACK).into()),
            output: self.measured_output(inputs.output).map(PackVoltage::from),
            current: StringCurrent::from_deciamperes(inputs.current),
        };
        [
            aphid_can::Message::BmsStatus(self.bms, status),
            aphid_can::Message::BmsMeasurements(self.bms, measurements),
        ]
        .iter()
        .map(|message| (message.id(), message.encode(counter).to_vec()))
        .collect()
    }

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

/// The bootloader of the supervisor while its application does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorBoot {
    /// Waits for **Catch bootloader**, and then starts the application at this
    /// time.
    Waiting(u32),
    /// Waits for commands.
    Caught,
}

/// The version of the supervisor's firmware. It is not that of the main MCU.
pub const SUPERVISOR_VERSION: SemVer = SemVer {
    major: 2,
    minor: 3,
    patch: 4,
};

/// How long the bootloader of the supervisor waits after a reset.
pub const SUPERVISOR_BOOT_WAIT: u32 = 500;

/// Where the driver holds the gear lever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lever {
    Rest,
    /// Toward D.
    Pulled,
    /// Toward R.
    Pushed,
}

/// The 12 V supply of the VCM.
pub const B_PLUS: Millivolts = Millivolts::new(13_200);

/// The car around the VCM. Every message takes one step.
pub struct Car {
    pub now: u32,
    pub vcm: Vcm,
    pub config: Config,
    /// The FRAM of the VCM, and the parameters from it. They are in use from
    /// the first request.
    pub memory: Memory,
    settings: Settings,
    /// What the main MCU read in its last step.
    inputs: Inputs,
    pub key: bool,
    /// The key is in START.
    pub start: bool,
    pub brake: bool,
    /// Brake switches that stay open, 1 and 2.
    pub brake_switch_broken: [bool; 2],
    /// The main MCU reads both brake switches as open.
    pub main_misses_brake: bool,
    pub lever: Lever,
    /// The wire of the switch D2 is open.
    pub lever_wire_open: bool,
    /// The travel of the pedal in %.
    pub pedal: u16,
    /// Whether the home switch reads as closed. `None` while it follows the
    /// pedal.
    pub home_switch: Option<bool>,
    /// ACCEL 1 and ACCEL 2 at the sensor in mV. `None` while they follow the
    /// pedal.
    pub signals: Option<[u32; 2]>,
    pub rpm: Option<i16>,
    /// The speed in the last status from the inverter that the main MCU got.
    pub reported_rpm: Option<i16>,
    pub interlock: bool,
    /// The voltage of the proximity pilot at the ADC pin in mV.
    pub proximity: u32,
    /// The wire of ACCEL 1 is open.
    pub accelerator_open: bool,
    /// Only the supervisor reads ACCEL 1 as open.
    pub supervisor_accelerator_open: bool,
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
    /// When the supervisor's application starts. Until then it sends and
    /// receives nothing.
    pub supervisor_start: u32,
    /// The supervisor's application has stopped, and its pins stay as they are.
    pub supervisor_hangs: bool,
    /// The same for the main application.
    pub main_hangs: bool,
    /// A software error in the main application: it changes what is sent.
    pub bug: Option<fn(&mut Outputs)>,
    /// The programming device asks for a reset in every step.
    pub reset_requested: bool,
    /// What the service tool sends on Aphid-CAN in every step.
    pub tool: Vec<BootFrame>,
    /// What the gateway put on each bus in the last step.
    pub to_ev_can: Vec<BootFrame>,
    pub to_aphid_can: Vec<BootFrame>,
    /// `None` while the application of the supervisor runs.
    pub supervisor_boot: Option<SupervisorBoot>,
    /// The application of the supervisor runs, but ignores a request to reset.
    pub supervisor_ignores_reset: bool,
    /// The main MCU measures safe power whatever the supervisor does.
    pub safe_power_reading_stuck: bool,
    /// The packs do not get the safe power that the supervisor switches on.
    pub safe_power_broken: bool,
    /// The contactor command does not reach the BMS controllers.
    pub command_lost: bool,
    /// The two wires of the serial link.
    pub serial_to_main_cut: bool,
    pub serial_to_supervisor_cut: bool,
    /// What the sense pin of high-side chip 1 reads for each output.
    pub high_side_sense: Channels<Millivolts>,

    pub supervisor: Option<Supervisor>,
    /// The pins and the message as the supervisor's last step left them.
    pub supervisor_outputs: vcm_supervision::Outputs,
    main_decoder: SupervisorToMainDecoder,
    supervisor_decoder: MainToSupervisorDecoder,
    /// What the main MCU sent in the last step.
    serial: Vec<u8>,
    ev_can: Vec<Frame>,
    aphid_can: Vec<Frame>,
    pub command: ContactorCommand,
    pub outputs: Outputs,
    pub counter: AliveCounter,
    /// Each change of the command, with its time.
    pub log: Vec<(u32, ContactorCommand)>,
}

impl Car {
    /// A car that wakes with the key in RUN.
    pub fn new() -> Self {
        Self::with_config(Config::default())
    }

    pub fn with_config(config: Config) -> Self {
        Self {
            config,
            ..Self::with_memory(Memory::filled(0))
        }
    }

    /// A car that wakes with the parameters in `memory`.
    pub fn with_memory(mut memory: Memory) -> Self {
        let settings = Settings::load(&mut memory, VERSION);
        Self {
            now: 0,
            vcm: Vcm::new(Instant::ZERO)
                .with_faults(settings.faults())
                .with_odometer(settings.odometer()),
            config: settings.config().clone(),
            memory,
            settings,
            inputs: Inputs::default(),
            key: true,
            start: false,
            brake: false,
            brake_switch_broken: [false; 2],
            main_misses_brake: false,
            lever: Lever::Rest,
            lever_wire_open: false,
            pedal: 0,
            home_switch: None,
            signals: None,
            rpm: Some(0),
            reported_rpm: None,
            interlock: true,
            proximity: NO_CABLE,
            accelerator_open: false,
            supervisor_accelerator_open: false,
            packs: [Bms::Front, Bms::Rear].map(Pack::new),
            link: 0,
            link_decay: 90,
            short: false,
            link_error: 0,
            inverter_silent: false,
            current: 0,
            supervisor_start: 0,
            supervisor_hangs: false,
            main_hangs: false,
            bug: None,
            reset_requested: false,
            tool: Vec::new(),
            to_ev_can: Vec::new(),
            to_aphid_can: Vec::new(),
            supervisor_boot: None,
            supervisor_ignores_reset: false,
            safe_power_reading_stuck: false,
            safe_power_broken: false,
            command_lost: false,
            serial_to_main_cut: false,
            serial_to_supervisor_cut: false,
            high_side_sense: Channels::default(),
            supervisor: None,
            supervisor_outputs: vcm_supervision::Outputs::default(),
            main_decoder: SupervisorToMainDecoder::new(),
            supervisor_decoder: MainToSupervisorDecoder::new(),
            serial: Vec::new(),
            ev_can: Vec::new(),
            aphid_can: Vec::new(),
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

    /// The string current in 0.1 A, which flows only through a closed string.
    fn string_current(&self) -> i16 {
        if self.packs.iter().all(|pack| pack.conducting.is_closed()) {
            self.current
        } else {
            0
        }
    }

    /// The accelerator as both MCUs read it at their pins.
    fn accelerator(&self) -> Accelerator {
        let supply = Millivolts::new(5_000);
        let signal1 = supply
            * self
                .config
                .pedal
                .signal_at(Fraction::from_percent(self.pedal));
        let [signal1, signal2] = self.signals.map_or([signal1, supply - signal1], |signals| {
            signals.map(Millivolts::new)
        });
        let pins = Accelerator {
            signal1,
            signal2,
            supply,
        }
        .at_pins();
        Accelerator {
            signal1: if self.accelerator_open {
                Millivolts::ZERO
            } else {
                pins.signal1
            },
            ..pins
        }
    }

    /// The status of the inverter as it sends it, in the layout on the `ev-can`
    /// wiki page.
    fn inverter_frame(&self) -> Option<Frame> {
        if self.inverter_silent {
            return None;
        }
        let half_volts = self.link.saturating_add_signed(self.link_error) / 500;
        let [voltage_high, voltage_low] = u16::try_from(half_volts).unwrap().to_be_bytes();
        // The highest value means that there is no valid speed.
        let speed = self.rpm.unwrap_or(0x3fff);
        let [speed_high, speed_low] = (speed << 1).to_be_bytes();
        let data = vec![voltage_high, voltage_low, 0, 0, speed_high, speed_low, 0, 0];
        Some((INVERTER_STATUS_ID, data))
    }

    /// Whether the brake switches 1 and 2 are closed.
    fn brake_switches(&self) -> [bool; 2] {
        self.brake_switch_broken.map(|broken| self.brake && !broken)
    }

    fn is_pedal_home(&self) -> bool {
        let pedal = &self.config.pedal;
        let signal = pedal.signal_at(Fraction::from_percent(self.pedal));
        self.home_switch
            .unwrap_or(signal.abs_diff(pedal.rest) < HOME_SWITCH_OPENS)
    }

    /// One step of 10 ms. What the main MCU sends takes one step to arrive.
    /// The other units answer in the step where they get it.
    pub fn step(&mut self) {
        let command = std::mem::take(&mut self.aphid_can);
        let aphid_can = self.step_packs(&command);

        let inverter = self.inverter_frame();
        let mut ev_can = std::mem::take(&mut self.ev_can);
        ev_can.extend(inverter.clone());
        let main = std::mem::take(&mut self.serial);
        self.to_ev_can = self.forward(Bus::AphidCan, &self.tool);
        let mut answers = self.inverter_answers();
        answers.extend(self.step_bootloader());
        let supervisor = self.step_supervisor(&ev_can, &main);
        if self.supervisor_outputs.reset && !self.supervisor_ignores_reset {
            answers.push(self.reset_supervisor());
        }
        self.to_aphid_can = self.forward(Bus::EvCan, &answers);

        if !self.main_hangs {
            self.step_main(inverter, &aphid_can, &supervisor);
        }
        self.now += 10;
    }

    /// The frames from a bus that the gateway puts on the other one.
    fn forward(&self, from: Bus, frames: &[BootFrame]) -> Vec<BootFrame> {
        if self.main_hangs || self.supervisor_outputs.main_ev_can_standby {
            return Vec::new();
        }
        frames
            .iter()
            .filter(|frame| self.outputs.gateway.forward(from, frame.id()).is_some())
            .copied()
            .collect()
    }

    /// The inverter answers each diagnostic request.
    fn inverter_answers(&self) -> Vec<BootFrame> {
        self.to_ev_can
            .iter()
            .filter(|frame| {
                frame.id() == INVERTER_DIAGNOSTIC_REQUEST_ID && self.outputs.pins.ev_ctrl
            })
            .filter_map(|_| BootFrame::new(INVERTER_DIAGNOSTIC_ANSWER_ID, &[0; 8]))
            .collect()
    }

    /// The supervisor enters its bootloader, and gives its wakeup frame.
    pub fn reset_supervisor(&mut self) -> BootFrame {
        self.supervisor = None;
        self.supervisor_outputs = vcm_supervision::Outputs::default();
        self.supervisor_boot = Some(SupervisorBoot::Waiting(self.now + SUPERVISOR_BOOT_WAIT));
        BootFrame::wakeup(NodeId::VCM_SUPERVISOR, &Ok(SUPERVISOR_VERSION))
    }

    /// The bootloader of the supervisor. Gives its answers.
    fn step_bootloader(&mut self) -> Vec<BootFrame> {
        let mut answers = Vec::new();
        for frame in &self.to_ev_can {
            let command = frame.as_command(NodeId::VCM_SUPERVISOR);
            self.supervisor_boot = match self.supervisor_boot {
                Some(SupervisorBoot::Waiting(_)) if frame.is_catch(NodeId::VCM_SUPERVISOR) => {
                    answers.push(BootFrame::response(Ok(())));
                    Some(SupervisorBoot::Caught)
                }
                Some(SupervisorBoot::Caught) if command.is_some() => {
                    answers.push(BootFrame::response(Ok(())));
                    (command != Some(Ok(Command::Start))).then_some(SupervisorBoot::Caught)
                }
                boot => boot,
            };
        }
        if matches!(self.supervisor_boot, Some(SupervisorBoot::Waiting(end)) if self.now >= end) {
            self.supervisor_boot = None;
        }
        answers
    }

    /// Both BMS controllers. Gives what they send.
    fn step_packs(&mut self, command: &[Frame]) -> Vec<Frame> {
        self.counter = self.counter.next();
        let command = command
            .iter()
            .filter(|_| !self.command_lost)
            .find_map(
                |(id, data)| match aphid_can::Message::decode(*id, data).unwrap() {
                    (aphid_can::Message::ContactorCommand(message), counter) => {
                        Some(Numbered { message, counter })
                    }
                    _ => None,
                },
            );
        // The voltages from before the contactors move decide whether they may.
        let mut inputs = self.outputs().map(|output| PackInputs {
            command,
            safe_power: self.supervisor_outputs.safe_power && !self.safe_power_broken,
            output,
            current: self.string_current(),
        });
        for (pack, inputs) in self.packs.iter_mut().zip(&inputs) {
            pack.step(self.now, inputs);
        }
        self.flow();
        for (inputs, output) in inputs.iter_mut().zip(self.outputs()) {
            inputs.output = output;
            inputs.current = self.string_current();
        }
        self.packs
            .iter()
            .zip(&inputs)
            .flat_map(|(pack, inputs)| pack.frames(self.now, inputs, self.counter))
            .collect()
    }

    /// The supervisor. Gives the bytes that it sends to the main MCU.
    fn step_supervisor(&mut self, ev_can: &[Frame], serial: &[u8]) -> Vec<u8> {
        if self.now < self.supervisor_start
            || self.supervisor_hangs
            || self.supervisor_boot.is_some()
        {
            return Vec::new();
        }
        let now = Instant::from_millis(self.now);
        let accelerator = self.accelerator();
        let [brake1, brake2] = self.brake_switches();
        let mut inputs = vcm_supervision::Inputs {
            interlock: self.interlock,
            accelerator: Accelerator {
                signal1: if self.supervisor_accelerator_open {
                    Millivolts::ZERO
                } else {
                    accelerator.signal1
                },
                ..accelerator
            },
            pedal_home: self.is_pedal_home(),
            brake1,
            brake2,
            ..vcm_supervision::Inputs::default()
        };
        for (id, data) in ev_can {
            // The keep-alives do not decode, and the firmware drops them too.
            if let Ok(message) = ev_can::Message::decode(*id, data) {
                inputs.receive_ev_can(message);
            }
        }
        for frame in &self.to_ev_can {
            inputs.receive_boot(frame);
        }
        for &byte in serial.iter().filter(|_| !self.serial_to_supervisor_cut) {
            if let Some(message) = self.supervisor_decoder.push(byte) {
                inputs.main = Some(message.unwrap());
            }
        }
        let supervisor = self
            .supervisor
            .get_or_insert_with(|| Supervisor::new(now).with_firmware(SUPERVISOR_VERSION));
        self.supervisor_outputs = supervisor.step(now, &inputs, &());
        let mut buffer = [0; SupervisorToMain::FRAME_SIZE];
        let bytes = self.supervisor_outputs.main.encode(&mut buffer).unwrap();
        bytes.to_vec()
    }

    /// The main application. It leaves what it sends for the next step.
    fn step_main(&mut self, inverter: Option<Frame>, aphid_can: &[Frame], serial: &[u8]) {
        let mut inputs = Inputs {
            received: self.receive(inverter, aphid_can, serial),
            new_odometer: self.inputs.new_odometer.take(),
            ..Inputs::default()
        };
        if self.reset_requested {
            let frame = BootFrame::reset_request(NodeId::VCM);
            inputs.received.receive_boot(&frame);
        }
        for frame in &self.tool {
            inputs.received.receive_boot(frame);
            inputs.received.service.receive_aphid_can(frame.id());
        }
        inputs.switches.ign = self.key;
        inputs.switches.interlock = self.interlock;
        inputs.switches.crank = self.start;
        if !self.main_misses_brake {
            [inputs.switches.brake1, inputs.switches.brake2] = self.brake_switches();
        }
        inputs.switches.d1 = self.lever == Lever::Pulled;
        inputs.switches.d2 = self.lever != Lever::Pulled && !self.lever_wire_open;
        inputs.switches.r1 = self.lever == Lever::Pushed;
        inputs.switches.r2 = self.lever != Lever::Pushed;
        // The switch to ground is open while the pedal is pressed.
        inputs.switches.pedal_home = !self.is_pedal_home();
        let accelerator = self.accelerator();
        inputs.analog.accel1 = accelerator.signal1;
        inputs.analog.accel2 = accelerator.signal2;
        inputs.analog.accel_supply = accelerator.supply;
        inputs.analog.pp = Millivolts::new(self.proximity);
        inputs.analog.b_plus = B_PLUS_DIVIDER.at_pin(B_PLUS);
        if self.supervisor_outputs.main.safe_power || self.safe_power_reading_stuck {
            inputs.analog.safe_power = SAFE_POWER_DIVIDER.at_pin(B_PLUS);
        }
        inputs.analog.high_side_sense = *self.high_side_sense.get(self.outputs.high_side_select);

        let now = Instant::from_millis(self.now);
        let mut outputs = self.vcm.step(now, &inputs, &self.config);
        self.inputs = Inputs {
            new_odometer: None,
            ..inputs
        };
        self.settings.store(&outputs, &mut self.memory);
        if let Some(bug) = self.bug {
            bug(&mut outputs);
        }
        if outputs.contactors != self.command {
            self.log.push((self.now, outputs.contactors));
        }
        self.command = outputs.contactors;
        self.outputs = outputs;

        let command = aphid_can::Message::ContactorCommand(self.command);
        let status = self.outputs.status;
        self.aphid_can = std::iter::once((command, self.counter))
            .chain(status.map(|status| (status.message, status.counter)))
            .map(|(message, counter)| (message.id(), message.encode(counter).to_vec()))
            .collect();
        if !self.supervisor_outputs.main_ev_can_standby {
            self.ev_can = self
                .outputs
                .ev_can
                .messages()
                .map(|message| (message.id(), message.encode().unwrap().as_slice().to_vec()))
                .collect();
        }
        let mut buffer = [0; MainToSupervisor::FRAME_SIZE];
        self.serial = self
            .outputs
            .supervisor
            .encode(&mut buffer)
            .unwrap()
            .to_vec();
    }

    /// Sends a request from the service tool to the VCM, and gives the answer.
    pub fn ask(&mut self, request: Request) -> Answer {
        self.ask_node(NodeId::VCM, request).unwrap()
    }

    /// The same for any node, with `None` when the VCM does not answer. Both go over
    /// the bus as frames.
    pub fn ask_node(&mut self, node: NodeId, request: Request) -> Option<Answer> {
        let frame = request.to_frame(node);
        let (to, request) = Request::from_frame(&frame).unwrap();
        let answer = self.settings.answer_from(
            to,
            request,
            &mut self.inputs,
            &self.outputs,
            &mut self.memory,
        )?;
        self.config = self.settings.config().clone();
        let frame = answer.to_frame(node);
        assert_eq!(Answer::from_frame(&frame), Ok((node, answer)));
        Some(answer)
    }

    /// The main MCU resets and its application starts after `silence`. The
    /// supervisor runs on.
    pub fn reset_main(&mut self, silence: u32) {
        self.main_hangs = true;
        self.run(silence);
        self.main_hangs = false;
        self.vcm = Vcm::new(Instant::from_millis(self.now));
    }

    /// The same car after the VCM has slept and woken again.
    pub fn restarted(&self) -> Self {
        Self::with_memory(self.memory.clone())
    }

    /// What the main MCU decodes in one step. It gets nothing from EV-CAN while
    /// the supervisor holds its transceiver in standby.
    fn receive(&mut self, inverter: Option<Frame>, aphid_can: &[Frame], serial: &[u8]) -> Received {
        let mut received = Received::default();
        let on_ev_can = !self.supervisor_outputs.main_ev_can_standby;
        if let Some((id, data)) = inverter.filter(|_| on_ev_can) {
            received.receive_ev_can(ev_can::Message::decode(id, &data).unwrap());
            self.reported_rpm = self.rpm;
        }
        for (id, data) in aphid_can {
            let (message, counter) = aphid_can::Message::decode(*id, data).unwrap();
            received.receive_aphid_can(message, counter);
        }
        for &byte in serial.iter().filter(|_| !self.serial_to_main_cut) {
            if let Some(message) = self.main_decoder.push(byte) {
                received.supervisor = Some(message.unwrap());
            }
        }
        received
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

    /// Steps until `condition` holds, and gives the time that it took.
    pub fn time_until(&mut self, condition: impl Fn(&Self) -> bool) -> u32 {
        let start = self.now;
        while !condition(self) {
            assert!(self.now - start < 10_000, "it never happens");
            self.step();
        }
        self.now - start
    }

    /// Closes the contactors, and keeps them closed for a second.
    pub fn close(mut self) -> Self {
        self.run_to(|state| state == State::Closed);
        self.run(1_000);
        assert!(self.vcm.faults().is_empty());
        self
    }

    /// A car with the contactors closed for a second.
    pub fn closed() -> Self {
        Self::new().close()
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
        assert!(!self.requests_safe_power());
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
        Self::closed().into_ready()
    }

    /// Turns the key to START with the brake applied.
    fn into_ready(mut self) -> Self {
        self.start = true;
        self.brake = true;
        self.step();
        self.start = false;
        assert_eq!(self.state(), MainState::Ready);
        self
    }

    /// A car with the lever moved once from neutral, and the brake released.
    pub fn driving(lever: Lever) -> Self {
        Self::new().drive(lever)
    }

    /// Closes, starts and selects a direction.
    pub fn drive(self, lever: Lever) -> Self {
        let mut car = self.close().into_ready();
        car.shift(lever);
        car.brake = false;
        car.step();
        assert_eq!(car.state(), MainState::Drive);
        car
    }

    /// A car in D that asks for all torque.
    pub fn at_full_torque() -> Self {
        let mut car = Self::driving(Lever::Pulled);
        car.rpm = Some(CRUISE);
        car.pedal = 100;
        car.run(2_000);
        assert!((149_000..=150_000).contains(&car.torque()));
        car
    }

    /// Moves the gear lever and lets it spring back.
    pub fn shift(&mut self, lever: Lever) {
        self.lever = lever;
        self.step();
        self.lever = Lever::Rest;
        self.step();
    }

    /// Whether the main application asks the supervisor for safe power.
    pub fn requests_safe_power(&self) -> bool {
        self.outputs.supervisor.safe_power_request
    }

    /// What the VCM sends on Aphid-CAN in the next 200 ms beside the contactor command.
    /// The command is first in each step, with at most one message after it.
    pub fn statuses(&mut self) -> Vec<aphid_can::Message> {
        let mut statuses = Vec::new();
        for _ in 0..20 {
            self.step();
            let mut messages = self
                .aphid_can
                .iter()
                .map(|(id, data)| aphid_can::Message::decode(*id, data).unwrap().0);
            let command = messages.next();
            assert_eq!(
                command,
                Some(aphid_can::Message::ContactorCommand(self.command))
            );
            statuses.extend(messages.next());
            assert_eq!(messages.next(), None);
        }
        statuses
    }

    /// What the VCM tells about its faults on Aphid-CAN in the next second.
    pub fn reports(&mut self) -> Vec<FaultReport> {
        let mut reports = Vec::new();
        for _ in 0..100 {
            self.step();
            for (id, data) in &self.aphid_can {
                let message = aphid_can::Message::decode(*id, data).unwrap().0;
                if let aphid_can::Message::FaultStatus(FaultStatus::Latched(report)) = message
                    && !reports.contains(&report)
                {
                    reports.push(report);
                }
            }
        }
        reports.sort_by_key(|report| report.position);
        assert!(
            reports
                .iter()
                .all(|report| usize::from(report.count) == reports.len())
        );
        reports
    }

    /// The state of the supervisor after its last step.
    pub fn supervisor_state(&self) -> SupervisorState {
        self.supervisor_outputs.main.state
    }

    /// The operating state that the VCM tells the supervisor.
    pub fn state(&self) -> MainState {
        self.outputs.supervisor.state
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
