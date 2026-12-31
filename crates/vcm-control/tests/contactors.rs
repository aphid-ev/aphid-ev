//! The contactor sequence with a simulated monitor, inverter and two
//! simulated BMS controllers. Each answers as its wiki page says.

use can2::{
    AliveCounter, BlockReason, BmsMeasurements, BmsState, BmsStatus, ContactorCommand, Contactors,
    Numbered, OpenReason, PackVoltage, RearContactors, StringCurrent, TripReason,
};
use ecu_core::{Application, Instant, Millivolts};
use ev_can::InverterStatus;
use proptest::prelude::*;
use vcm_common::link::{Link, MainToMonitor, MonitorState, MonitorToMain};
use vcm_control::contactors::State;
use vcm_control::inputs::ReceivedBms;
use vcm_control::{Config, Fault, Faults, Inputs, Vcm};

/// The voltage of each pack in mV.
const PACK: u32 = 180_000;
/// A BMS follows the commands this long after wake.
const BMS_START: u32 = 150;
/// When a BMS reads the auxiliary contacts after a change of a main output.
const CONTACT_READING: u32 = 40;
/// How many steps a contactor conducts after its output has gone off. Three
/// times the 10 ms of the datasheet, to have a margin.
const RELEASE_STEPS: usize = 3;

const FRONT: usize = 0;
const REAR: usize = 1;

/// One pack with its contactors and its BMS.
#[derive(Debug, Clone, Default)]
struct Pack {
    /// Contactors that conduct whatever the coil does.
    welded: Contactors,
    /// The auxiliary contacts read open.
    contact_lead_broken: bool,
    /// The parameter for contactors without auxiliary contacts is set.
    has_no_contacts: bool,
    /// The BMS reports `V_out` as unknown.
    output_unknown: bool,
    /// Taken from `V_out` in mV.
    output_drop: u32,
    /// Sends nothing.
    silent: bool,
    state: Option<BmsState>,
    open_request: Option<OpenReason>,
    stack_voltage_fault: bool,
    /// The BMS sees safe power whatever the monitor does.
    safe_power_stuck: bool,

    outputs: Contactors,
    /// The outputs of the last steps, the newest first.
    before: [Contactors; RELEASE_STEPS],
    conducting: Contactors,
    contact_mismatch: bool,
    changed: u32,
}

impl Pack {
    /// Drives the outputs. A contactor closes at once and opens late, which is
    /// the worst case for an overlap.
    fn drive(&mut self, now: u32, outputs: Contactors) {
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

    fn has_positive_path(&self) -> bool {
        self.conducting.positive || self.conducting.precharge
    }
}

/// The car around the VCM. Every message takes one step.
struct Car {
    now: u32,
    vcm: Vcm,
    key: bool,
    interlock: bool,
    /// The wire of ACCEL 1 is open.
    accelerator_open: bool,
    packs: [Pack; 2],
    /// The voltage of the DC link in mV.
    link: u32,
    /// The part of the link voltage in % that stays after 10 ms with the
    /// contactors open.
    link_decay: u32,
    /// The HV bus is shorted.
    short: bool,
    /// Added to `V_link` in mV.
    link_error: i32,
    inverter_silent: bool,
    /// The string current in 0.1 A while closed.
    current: i16,
    /// The monitor does not switch safe power on.
    monitor_refuses: bool,

    monitor: Link<MainToMonitor>,
    to_monitor: Option<MainToMonitor>,
    safe_power: bool,
    /// What the BMS controllers see of it, a step later.
    seen_safe_power: bool,
    command: ContactorCommand,
    counter: AliveCounter,
    /// Each change of the command, with its time.
    log: Vec<(u32, ContactorCommand)>,
}

impl Car {
    /// A car that wakes with the key in RUN.
    fn new() -> Self {
        Self {
            now: 0,
            vcm: Vcm::new(Instant::ZERO),
            key: true,
            interlock: true,
            accelerator_open: false,
            packs: Default::default(),
            link: 0,
            link_decay: 90,
            short: false,
            link_error: 0,
            inverter_silent: false,
            current: 0,
            monitor_refuses: false,
            monitor: Link::new(Instant::ZERO, None),
            to_monitor: None,
            safe_power: false,
            seen_safe_power: false,
            command: ContactorCommand::default(),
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
    fn flow(&mut self) {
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
    fn outputs(&self) -> [u32; 2] {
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

    fn received(&self, index: usize) -> ReceivedBms {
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
    fn step(&mut self) {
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
        // The gear lever at rest.
        inputs.switches.d2 = true;
        inputs.switches.r2 = true;
        // A released pedal at the ADC pins.
        inputs.analog.accel1 = Millivolts::new(if self.accelerator_open { 0 } else { 408 });
        inputs.analog.accel2 = Millivolts::new(2_592);
        inputs.analog.accel_supply = Millivolts::new(2_500);
        inputs.received.front_bms = self.received(FRONT);
        inputs.received.rear_bms = self.received(REAR);
        if !self.inverter_silent {
            inputs.received.inverter_status = Some(InverterStatus {
                dc_link: Millivolts::new(self.link.saturating_add_signed(self.link_error)),
                ..InverterStatus::default()
            });
        }
        self.seen_safe_power = self.safe_power;
        if let Some(message) = self.to_monitor {
            self.monitor.receive(now, message);
            self.safe_power = message.safe_power_request && self.interlock && !self.monitor_refuses;
        }
        inputs.received.monitor = Some(MonitorToMain {
            header: self.monitor.send(),
            state: if self.safe_power {
                MonitorState::Active
            } else {
                MonitorState::Init
            },
            safe_power: self.safe_power,
            ..MonitorToMain::default()
        });

        let outputs = self.vcm.step(now, &inputs, &Config::default());
        self.to_monitor = Some(outputs.monitor);
        if outputs.contactors != self.command {
            self.log.push((self.now, outputs.contactors));
        }
        self.command = outputs.contactors;
        self.now += 10;
    }

    fn run(&mut self, millis: u32) {
        for _ in 0..millis / 10 {
            self.step();
        }
    }

    /// Runs until the sequence is in `state`, and gives the time.
    fn run_to(&mut self, state: impl Fn(State) -> bool) -> u32 {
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
    fn closed() -> Self {
        let mut car = Self::new();
        car.run_to(|state| state == State::Closed);
        car.run(1_000);
        assert!(car.vcm.faults().is_empty());
        car
    }

    /// Runs a car that fails to close, and checks that it stays open with
    /// only `fault`.
    fn assert_no_close(mut self, fault: Fault) {
        self.run_to(|state| state == State::Fault);
        assert_eq!(self.vcm.faults(), Faults::only(fault));
        self.assert_stays_open();
    }

    fn assert_stays_open(&mut self) {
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
    fn is_front_connected(&self) -> bool {
        self.packs[FRONT].conducting.is_closed() || self.command.front.is_closed()
    }

    /// Whether the last step commanded every contactor open.
    fn is_open(&self) -> bool {
        self.command.is_open()
    }
}

fn front(contactors: &str) -> Contactors {
    Contactors {
        negative: contactors.contains('-'),
        positive: contactors.contains('+'),
        precharge: contactors.contains('p'),
    }
}

fn command(front_contactors: &str, rear_contactors: &str) -> ContactorCommand {
    let rear = front(rear_contactors);
    ContactorCommand {
        front: front(front_contactors),
        rear: RearContactors {
            negative: rear.negative,
            positive: rear.positive,
        },
        ..ContactorCommand::default()
    }
}

#[test]
fn a_close_runs_every_step_of_the_wiki_page() {
    let mut car = Car::new();
    let closed = car.run_to(|state| state == State::Closed);
    car.run(5_000);
    assert!(car.vcm.faults().is_empty());
    assert_eq!(car.vcm.contactor_state(), State::Closed);

    // The first change is the fault clear of the wake.
    let steps: Vec<_> = car.log.iter().skip(1).map(|(_, step)| *step).collect();
    assert_eq!(
        steps,
        [
            command("", ""),
            command("-", "-"),
            command("", ""),
            command("+", "+"),
            command("", ""),
            command("-", "-+"),
            command("-p", "-+"),
            command("-+p", "-+"),
            command("-+", "-+"),
        ]
    );
    let times: Vec<_> = car
        .log
        .windows(2)
        .skip(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .collect();
    let [weld1, gap1, weld2, gap2, rear, precharge, positive] = times[..] else {
        panic!("{times:?}");
    };
    assert_eq!([weld1, weld2], [100; 2]);
    assert_eq!([gap1, gap2], [50; 2]);
    assert_eq!([rear, positive], [50; 2]);
    assert!((30..=100).contains(&precharge), "{precharge}");
    assert_eq!(closed, car.log.last().unwrap().0 + 50);
    assert!(closed < 1_000, "{closed}");

    // Each BMS measures the offset of its current before the first contactor
    // closes.
    let first = car.log[2].0;
    assert!(first >= BMS_START + 300, "{first}");
}

#[test]
fn nothing_closes_without_the_key() {
    let mut car = Car::new();
    car.key = false;
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Open);
    assert!(car.is_open());
    assert!(!car.to_monitor.unwrap().safe_power_request);

    car.key = true;
    car.run_to(|state| state == State::Closed);
}

#[test]
fn a_bms_that_is_not_ready_500_ms_after_wake_refuses_the_close() {
    type Break = fn(&mut Pack);
    let blocked = BmsState::Blocked(BlockReason::Started);
    let both: [(Break, Fault); 7] = [
        (
            |pack| pack.state = Some(BmsState::Tripped(TripReason::CurrentHigh)),
            Fault::BmsTrip,
        ),
        (
            |pack| pack.open_request = Some(OpenReason::CellVoltageLow),
            Fault::BmsOpenRequest,
        ),
        (|pack| pack.safe_power_stuck = true, Fault::SafePowerStuck),
        (|pack| pack.output_unknown = true, Fault::VoltageUnknown),
        (|pack| pack.stack_voltage_fault = true, Fault::StackVoltage),
        (|pack| pack.welded = front("-+"), Fault::WeldedContactor),
        (|pack| pack.welded = front("-"), Fault::WeldedContactor),
    ];
    for index in [FRONT, REAR] {
        for (n, (break_pack, fault)) in both.into_iter().enumerate() {
            let mut car = Car::new();
            break_pack(&mut car.packs[index]);
            // With one weld only the auxiliary contact tells.
            car.packs[index].contact_mismatch = n == 6;
            let time = car.run_to(|state| state == State::Fault);
            assert_eq!(time, 500, "{fault:?}");
            assert_eq!(car.vcm.faults(), Faults::only(fault));
            car.assert_stays_open();
        }

        let mut car = Car::new();
        car.packs[index].state = Some(blocked);
        let missing = [Fault::FrontBmsMissing, Fault::RearBmsMissing][index];
        car.assert_no_close(missing);
    }
}

#[test]
fn the_wake_clears_a_trip_whose_cause_has_gone() {
    let mut car = Car::new();
    car.packs[REAR].state = Some(BmsState::Tripped(TripReason::CurrentHigh));
    car.run(200);
    assert!(car.command.fault_clear && car.is_open());
    // The BMS has seen it.
    car.packs[REAR].state = None;
    car.run_to(|state| state == State::Closed);
    assert!(!car.command.fault_clear);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn safe_power_that_does_not_come_refuses_the_close() {
    let mut car = Car::new();
    car.monitor_refuses = true;
    let start = car.run_to(|state| state == State::Enabling);
    assert_eq!(car.run_to(|state| state == State::Opening), start + 100);
    car.assert_no_close(Fault::SafePowerMissing);
}

/// The wake finds a contactor that has welded before it, by its auxiliary
/// contact. Here it welds after that, and only the voltages can tell.
#[test]
fn the_voltages_find_each_welded_contactor() {
    for (index, welded, step) in [
        (FRONT, "+", State::CheckingPositives),
        (FRONT, "p", State::CheckingPositives),
        (REAR, "+", State::CheckingPositives),
        (FRONT, "-", State::CheckingNegatives),
        (REAR, "-", State::CheckingNegatives),
    ] {
        let mut car = Car::new();
        car.packs[index].has_no_contacts = true;
        car.run_to(|state| state == State::Enabling);
        car.packs[index].welded = front(welded);
        let start = car.run_to(|state| state == step);
        let end = car.run_to(|state| state != step);
        assert_eq!(end, start + 100, "{welded}");
        assert_eq!(car.vcm.contactor_state(), State::Opening);
        assert!(car.is_open());
        car.assert_no_close(Fault::WeldedContactor);
    }
}

/// With the `V_out` lead broken as well, so that only the contact can tell.
#[test]
fn the_auxiliary_contacts_find_each_welded_main_contactor() {
    for (index, welded, step) in [
        (FRONT, "+", State::CheckingPositives),
        (REAR, "+", State::CheckingPositives),
        (FRONT, "-", State::CheckingNegatives),
        (REAR, "-", State::CheckingNegatives),
    ] {
        let mut car = Car::new();
        car.packs[index].output_drop = PACK;
        car.run_to(|state| state == State::Enabling);
        car.packs[index].welded = front(welded);
        car.run_to(|state| state == step);
        car.run_to(|state| state != step);
        assert_eq!(car.vcm.contactor_state(), State::Opening, "{welded}");
        car.assert_no_close(Fault::WeldedContactor);
    }
}

#[test]
fn a_pack_that_does_not_connect_stops_the_close() {
    for (index, step) in [(REAR, State::ClosingRear), (FRONT, State::OpeningPrecharge)] {
        for unknown in [false, true] {
            let mut car = Car::new();
            car.run_to(|state| state == step);
            car.packs[index].output_drop = 5_100;
            car.packs[index].output_unknown = unknown;
            car.run_to(|state| state == State::Opening);
            assert!(car.is_open());
            car.assert_no_close(if unknown {
                Fault::VoltageUnknown
            } else {
                Fault::OutputBelowStack
            });
        }
    }
}

#[test]
fn a_short_circuit_fails_the_precharge_three_times() {
    let mut car = Car::new();
    car.short = true;
    let mut starts = Vec::new();
    for _ in 0..3 {
        let start = car.run_to(|state| matches!(state, State::Precharging { .. }));
        assert_eq!(car.run_to(|state| state == State::Opening), start + 100);
        assert!(car.is_open());
        starts.push(start);
    }
    assert_eq!(car.vcm.faults(), Faults::only(Fault::PrechargeFailed));
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] >= 30_000, "{starts:?}");
    }
    car.assert_no_close(Fault::PrechargeFailed);
}

/// The front pack sees no current when the circuit outside is open, and only
/// the inverter knows that the link is empty.
#[test]
fn the_precharge_needs_the_inverter() {
    for silent in [false, true] {
        let mut car = Car::new();
        car.inverter_silent = silent;
        car.link_error = -15_100;
        let start = car.run_to(|state| matches!(state, State::Precharging { .. }));
        assert_eq!(car.run_to(|state| state == State::Opening), start + 500);
        assert!(car.vcm.faults().is_empty());
    }
}

#[test]
fn a_precharge_that_works_the_second_time_closes() {
    let mut car = Car::new();
    car.short = true;
    car.run_to(|state| matches!(state, State::Precharging { .. }));
    car.run_to(|state| state == State::Open);
    car.short = false;
    car.run_to(|state| state == State::Closed);
    assert!(car.now > 30_000);
    assert!(car.vcm.faults().is_empty());
}

/// Turning the key must not skip the time in which the resistor cools.
#[test]
fn the_key_does_not_shorten_the_rest_of_the_resistor() {
    let mut car = Car::new();
    car.short = true;
    let first = car.run_to(|state| matches!(state, State::Precharging { .. }));
    car.run(1_000);
    car.key = false;
    car.run(1_000);
    car.key = true;
    let second = car.run_to(|state| matches!(state, State::Precharging { .. }));
    assert!(second - first >= 30_000);
}

#[test]
fn a_key_off_opens_when_the_current_is_below_5_a() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.run(100);
    car.key = false;
    let start = car.run_to(|state| state == State::Unloading);
    car.run(200);
    assert_eq!(car.command, command("-+", "-+"));
    assert!(car.to_monitor.unwrap().safe_power_request);
    car.current = -49;
    car.step();
    assert!(car.is_open());
    assert!(!car.to_monitor.unwrap().safe_power_request);
    assert!(car.now - start < 300);

    assert_eq!(car.vcm.contactor_state(), State::Opening);
    car.run_to(|state| state == State::Open);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn a_controlled_open_waits_at_most_a_second() {
    let mut car = Car::closed();
    car.current = 50;
    car.run(100);
    car.key = false;
    let start = car.run_to(|state| state == State::Unloading);
    assert_eq!(car.run_to(|state| state == State::Opening), start + 1_000);
    assert!(car.is_open());
}

#[test]
fn a_short_dropout_of_the_key_does_not_open() {
    let mut car = Car::closed();
    car.key = false;
    car.run(90);
    car.key = true;
    car.run(1_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
}

/// Until the inverter has discharged the link, the voltage at the terminals
/// looks like a weld.
#[test]
fn a_new_close_waits_until_the_link_is_discharged() {
    let mut car = Car::closed();
    car.link_decay = 99;
    car.key = false;
    car.run_to(|state| state == State::Open);
    assert!(car.link > 200_000);
    car.key = true;
    car.run(500);
    assert_eq!(car.vcm.contactor_state(), State::Open);
    car.run_to(|state| state == State::Closed);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn a_key_off_during_a_close_opens_at_once() {
    for step in 0..60 {
        let mut car = Car::new();
        car.run_to(|state| state == State::Enabling);
        car.run(step * 10);
        car.key = false;
        car.run(110);
        assert!(car.is_open() || car.vcm.contactor_state() == State::Unloading);
        car.run(1_000);
        assert_eq!(car.vcm.contactor_state(), State::Open, "{step}");
        assert!(car.vcm.faults().is_empty(), "{:?}", car.vcm.faults());
    }
}

/// Safe power comes on after the VCM has already released it.
#[test]
fn a_key_off_just_after_the_request_is_no_fault() {
    let mut car = Car::new();
    let enabling = car.run_to(|state| state == State::Enabling);
    for steps in 5..15 {
        let mut car = Car::new();
        car.run(enabling - steps * 10);
        car.key = false;
        car.run(2_000);
        assert_eq!(car.vcm.contactor_state(), State::Open, "{steps}");
        assert!(car.vcm.faults().is_empty(), "{:?}", car.vcm.faults());
    }
}

#[test]
fn safe_power_that_stays_after_the_release_is_a_fault() {
    let mut car = Car::closed();
    car.key = false;
    car.run_to(|state| state == State::Unloading);
    car.packs[REAR].safe_power_stuck = true;
    let start = car.run_to(|state| state == State::Opening);
    assert_eq!(car.run_to(|state| state == State::Fault), start + 100);
    car.assert_no_close(Fault::SafePowerStuck);
}

#[test]
fn a_contactor_that_welds_while_closed_is_found_after_the_open() {
    let mut car = Car::closed();
    car.packs[FRONT].welded = front("-");
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::WeldedContactor);
}

#[test]
fn a_fault_that_cannot_wait_opens_in_the_same_step() {
    type Break = fn(&mut Car);
    let faults: [(Break, Fault); 4] = [
        (
            |car| car.packs[REAR].state = Some(BmsState::Blocked(BlockReason::Started)),
            Fault::BmsBlocked,
        ),
        (
            |car| car.packs[FRONT].state = Some(BmsState::Tripped(TripReason::CurrentHigh)),
            Fault::BmsTrip,
        ),
        (
            |car| car.packs[FRONT].state = Some(BmsState::Blocked(BlockReason::SafePowerLost)),
            Fault::SafePowerLost,
        ),
        (|car| car.interlock = false, Fault::InterlockOpen),
    ];
    for (break_car, fault) in faults {
        let mut car = Car::closed();
        car.current = 2_000;
        car.run(100);
        break_car(&mut car);
        car.step();
        assert!(car.is_open(), "{fault:?}");
        assert!(!car.to_monitor.unwrap().safe_power_request);
        assert!(car.vcm.faults().contains(fault), "{:?}", car.vcm.faults());
        car.run(200);
        car.assert_stays_open();
    }
}

#[test]
fn a_lost_bms_opens_both_packs() {
    for index in [FRONT, REAR] {
        let mut car = Car::closed();
        car.current = 2_000;
        car.packs[index].silent = true;
        car.run(90);
        assert!(!car.is_open());
        car.step();
        assert!(car.is_open());
        let lost = [Fault::FrontBmsLost, Fault::RearBmsLost][index];
        assert_eq!(car.vcm.faults(), Faults::only(lost));
        car.run(200);
        car.assert_stays_open();
    }
}

#[test]
fn an_open_request_reduces_the_current_first() {
    let mut car = Car::closed();
    car.current = 2_000;
    car.run(100);
    car.packs[REAR].open_request = Some(OpenReason::CellVoltageLow);
    car.step();
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert_eq!(car.command, command("-+", "-+"));
    car.run(300);
    car.current = 0;
    car.step();
    assert!(car.is_open());
    // The BMS trips 1.5 s after its request.
    car.assert_no_close(Fault::BmsOpenRequest);
}

/// The simulated monitor does not cut safe power for it.
#[test]
fn a_faulty_accelerator_reduces_the_current_first() {
    let mut car = Car::closed();
    car.current = 500;
    car.accelerator_open = true;
    car.run(100);
    assert!(car.vcm.faults().is_empty());
    car.step();
    assert_eq!(car.vcm.faults(), Faults::only(Fault::Accelerator));
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert!(!car.is_open());

    car.run(500);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    car.current = 0;
    car.run_to(|state| state == State::Fault);
    // It stays latched when the wire makes contact again.
    car.accelerator_open = false;
    car.assert_no_close(Fault::Accelerator);
}

#[test]
fn an_immediate_open_does_not_wait_for_a_controlled_one() {
    let mut car = Car::closed();
    car.current = 2_000;
    car.key = false;
    car.run_to(|state| state == State::Unloading);
    car.interlock = false;
    car.step();
    assert!(car.is_open());
}

#[test]
fn a_wrong_output_voltage_opens_after_100_ms() {
    for index in [FRONT, REAR] {
        for unknown in [false, true] {
            let break_pack = |car: &mut Car, broken: bool| {
                car.packs[index].output_unknown = broken && unknown;
                car.packs[index].output_drop = if broken { 5_100 } else { 5_000 };
            };
            let mut car = Car::closed();
            break_pack(&mut car, true);
            car.run(100);
            break_pack(&mut car, false);
            car.run(1_000);
            assert_eq!(car.vcm.contactor_state(), State::Closed);

            break_pack(&mut car, true);
            car.run(110);
            assert_eq!(car.vcm.contactor_state(), State::Unloading);
            car.assert_no_close(if unknown {
                Fault::VoltageUnknown
            } else {
                Fault::OutputBelowStack
            });
        }
    }
}

#[test]
fn a_fault_that_is_only_recorded_refuses_the_next_close() {
    // V_link 21 V too high for 1 s.
    let mut car = Car::closed();
    car.link_error = 19_900;
    car.run(5_000);
    assert!(car.vcm.faults().is_empty());
    car.link_error = 20_100;
    car.run(1_000);
    assert!(car.vcm.faults().is_empty());
    car.step();
    assert_eq!(
        car.vcm.faults(),
        Faults::only(Fault::MeasurementDisagreement)
    );
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::MeasurementDisagreement);
}

#[test]
fn a_broken_auxiliary_lead_is_recorded_after_the_close() {
    let mut car = Car::new();
    let closing = car.run_to(|state| state == State::ClosingFront);
    car.packs[FRONT].contact_lead_broken = true;
    let closed = car.run_to(|state| state == State::Closed);
    car.run(90);
    assert!(car.vcm.faults().is_empty());
    car.step();
    assert_eq!(car.vcm.faults(), Faults::only(Fault::AuxiliaryContactOpen));
    assert!(closed - closing >= 100);
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::AuxiliaryContactOpen);
}

/// Something that goes wrong or changes during a run.
#[derive(Debug, Clone, Copy)]
enum Event {
    Key(bool),
    Interlock(bool),
    Short(bool),
    Silent(usize, bool),
    Blocked(usize, bool),
    OpenRequest(usize, bool),
    OutputUnknown(usize, bool),
    MonitorRefuses(bool),
    InverterSilent(bool),
    /// One contactor welds at the start.
    Welded(usize, u8),
}

impl Event {
    fn any() -> impl Strategy<Value = Self> {
        let pack = 0..2usize;
        prop_oneof![
            any::<bool>().prop_map(Self::Key),
            any::<bool>().prop_map(Self::Interlock),
            any::<bool>().prop_map(Self::Short),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::Silent(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::Blocked(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::OpenRequest(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::OutputUnknown(pack, on)),
            any::<bool>().prop_map(Self::MonitorRefuses),
            any::<bool>().prop_map(Self::InverterSilent),
            (pack, 0..3u8).prop_map(|(pack, contactor)| Self::Welded(pack, contactor)),
        ]
    }

    fn apply(self, car: &mut Car) {
        match self {
            Self::Key(on) => car.key = on,
            Self::Interlock(closed) => car.interlock = closed,
            Self::Short(on) => car.short = on,
            Self::Silent(pack, on) => car.packs[pack].silent = on,
            Self::Blocked(pack, on) => {
                car.packs[pack].state = on.then_some(BmsState::Blocked(BlockReason::CommandLost));
            }
            Self::OpenRequest(pack, on) => {
                car.packs[pack].open_request = on.then_some(OpenReason::CurrentHigh);
            }
            Self::OutputUnknown(pack, on) => car.packs[pack].output_unknown = on,
            Self::MonitorRefuses(on) => car.monitor_refuses = on,
            Self::InverterSilent(on) => car.inverter_silent = on,
            // A weld in the middle of a sequence is a second fault.
            Self::Welded(pack, contactor) if car.now == 0 => {
                car.packs[pack].welded = front(["-", "+", "p"][usize::from(contactor)]);
            }
            Self::Welded(..) => {}
        }
    }
}

proptest! {
    /// Whatever happens and when, `Car::flow` finds no inrush current, and an
    /// open that has begun ends with every contactor open.
    #[test]
    fn the_packs_never_connect_without_precharge(
        first in Event::any(),
        events in proptest::collection::vec((0..120u32, Event::any()), 0..12),
    ) {
        let mut car = Car::new();
        first.apply(&mut car);
        for (steps, event) in events {
            // A short of the closed bus is for the fuse, not the sequence. So
            // is one in the step where the front pack connects.
            car.run(steps * 10);
            if !matches!(event, Event::Short(true)) || !car.is_front_connected() {
                event.apply(&mut car);
            }
        }
        car.key = false;
        car.run(1_500);
        prop_assert!(car.is_open());
        prop_assert!(!car.to_monitor.unwrap().safe_power_request);
    }
}
