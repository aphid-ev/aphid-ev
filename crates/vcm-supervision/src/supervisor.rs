//! The supervisor application's state and its step function, from the
//! `supervisor-firmware` wiki page: the states Init, Active, Stopping and Fault.
//!
//! For some faults the supervisor first asks the main application to stop the
//! car, in Stopping. It cuts safe power itself when that does not happen.
//!
//! A fault latches. The only way out of Fault is a new [`Supervisor`],
//! which the binary makes at reset, so a key cycle is what clears it.

use crate::accelerator::AcceleratorCheck;
use crate::checks::{DirectionCheck, DriveConditions, TorqueCheck};
use boot_protocol::{Frame as BootFrame, NodeId, SemVer};
use ecu_core::{Application, Duration, Fresh, HeartbeatStatus, Instant, Millivolts};
use ev_can::{InverterStatus, Message, TorqueRequest};
use vcm_common::high_side::{Channel, Channels, HighSideSense, Load};
use vcm_common::link::{
    Accelerator, Link, MainToSupervisor, STOP_TIMEOUT, STOP_TORQUE_TIMEOUT, SupervisorFault,
    SupervisorState, SupervisorToMain,
};

/// How long the supervisor uses a motor speed after the inverter reported it,
/// from the `supervisor-firmware` wiki page. After that the car counts as
/// standing.
pub const MOTOR_SPEED_TIMEOUT: Duration = Duration::from_millis(100);

/// Everything the supervisor reads in one step. The supervisor uses only its own
/// inputs, even where the main MCU reads the same signal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inputs {
    /// High while the HV interlock loop is closed.
    pub interlock: bool,
    /// ACCEL 1, ACCEL 2 and the sensor supply at the supervisor's ADC pins.
    pub accelerator: Accelerator,
    /// The home switch of the pedal, true while closed.
    pub pedal_home: bool,
    /// The two brake switches, true while closed.
    pub brake1: bool,
    pub brake2: bool,
    /// The sense pin of high-side chip 2 at the ADC pin, sampled for this
    /// step with the channel selected that the last step returned.
    pub high_side_sense: Millivolts,
    /// The newest message from the main MCU since the last step, decoded
    /// and with a good CRC. `None` when none arrived.
    pub main: Option<MainToSupervisor>,
    /// The newest torque request on EV-CAN since the last step, decoded and
    /// with a good CRC. `None` when none arrived.
    pub torque_request: Option<TorqueRequest>,
    /// The newest valid speed of the motor since the last step, positive
    /// forward, from the inverter's status on EV-CAN.
    pub motor_rpm: Option<i16>,
    /// The programming device has asked the supervisor to reset into its
    /// bootloader.
    pub reset_requested: bool,
}

impl Inputs {
    /// Sorts a decoded EV-CAN message into its field. A newer message of the
    /// same kind replaces the older one. Messages the supervisor does not use
    /// are dropped, and so is a status without a valid speed.
    pub fn receive_ev_can(&mut self, message: Message) {
        match message {
            Message::TorqueRequest(request) => self.torque_request = Some(request),
            Message::InverterStatus(InverterStatus { rpm: Some(rpm), .. }) => {
                self.motor_rpm = Some(rpm);
            }
            _ => {}
        }
    }

    /// Takes a frame of the bootloader's protocol from EV-CAN. Only a **Reset
    /// request** for the supervisor counts.
    pub fn receive_boot(&mut self, frame: &BootFrame) {
        self.reset_requested |= frame.as_reset_request() == Some(NodeId::VCM_SUPERVISOR);
    }
}

/// Every output of the supervisor MCU. The binary applies all of it each step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outputs {
    /// SAFE PWR, the high side of the contactor coils. On only in Active and
    /// Stopping.
    pub safe_power: bool,
    /// The standby pin of the main MCU's EV-CAN transceiver, true for
    /// standby. Set in Fault when the fault blames the main MCU, see
    /// [`SupervisorFault::blames_main`].
    pub main_ev_can_standby: bool,
    /// The reset pin of the main MCU, true to hold it in reset. The supervisor
    /// does not use it yet, so it stays released.
    pub main_reset: bool,
    /// The output of high-side chip 2 to put on its sense pin.
    pub high_side_select: Channel,
    /// The load on SAFE PWR, which is output 0 of chip 2. For the service
    /// tool: the supervisor does not react to it.
    pub safe_power_load: Load,
    /// The message to the main MCU.
    pub main: SupervisorToMain,
    /// The supervisor itself resets into its bootloader, after it has applied
    /// everything else. Never with safe power on.
    pub reset: bool,
}

/// The supervisor application. A new one is made at every reset.
#[derive(Debug, Clone)]
pub struct Supervisor {
    firmware: SemVer,
    state: SupervisorState,
    /// When the supervisor entered its state.
    entered: Instant,
    /// The link to the main MCU. The main MCU may take its time to start:
    /// it is lost only once it has been present, and the supervisor stays in
    /// Init until then.
    main: Link<MainToSupervisor>,
    accelerator: AcceleratorCheck,
    torque: TorqueCheck,
    direction: DirectionCheck,
    motor_rpm: Fresh<i16>,
    high_side: HighSideSense,
}

impl Supervisor {
    /// The application as it starts at `now`, in Init.
    pub const fn new(now: Instant) -> Self {
        Self {
            firmware: SemVer::NONE,
            state: SupervisorState::Init,
            entered: now,
            main: Link::new(now, None),
            accelerator: AcceleratorCheck::new(),
            torque: TorqueCheck::new(),
            direction: DirectionCheck::new(),
            motor_rpm: Fresh::new(MOTOR_SPEED_TIMEOUT),
            high_side: HighSideSense::new(now),
        }
    }

    /// Reports `firmware` as the version of the running firmware.
    pub const fn with_firmware(self, firmware: SemVer) -> Self {
        Self { firmware, ..self }
    }

    /// The state after the last step.
    pub const fn state(&self) -> SupervisorState {
        self.state
    }

    /// Whether safe power is on in the state after the last step.
    const fn has_safe_power(&self) -> bool {
        matches!(
            self.state,
            SupervisorState::Active | SupervisorState::Stopping(_)
        )
    }

    /// Whether the supervisor may switch safe power on: the interlock loop is
    /// closed, the pedal is released and the main MCU's torque requests
    /// are fresh and within the limits. A broken wire can read as a released pedal, so the
    /// accelerator also has to be plausible at this step, not only free of a
    /// confirmed fault.
    ///
    /// Here both the home switch and ACCEL 1 have to say that the pedal is
    /// released. That finds a lever that has moved on the sensor shaft, two
    /// signals that are shorted together and a switch with a broken wire.
    fn may_activate(&self, now: Instant, inputs: &Inputs, conditions: &DriveConditions) -> bool {
        inputs.interlock
            && self.torque.is_fresh(now)
            && self.torque.is_within_limits(conditions)
            && !inputs.accelerator.signal_implausible()
            && !inputs.accelerator.supply_out_of_range()
            && inputs.pedal_home
            && inputs.accelerator.is_below_released_limit()
    }

    /// Whether the main application, which still asks for safe power, has not
    /// done in time what [`SupervisorState::Stopping`] asks for.
    fn ignores_stop(&self, now: Instant) -> bool {
        let stopping = now - self.entered;
        stopping >= STOP_TIMEOUT || stopping >= STOP_TORQUE_TIMEOUT && !self.torque.is_unloaded()
    }
}

impl Application for Supervisor {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = ();

    /// Runs one step at `now`, every 10 ms. The supervisor has no parameters;
    /// its limits are constants.
    fn step(&mut self, now: Instant, inputs: &Inputs, _config: &()) -> Outputs {
        if let Some(message) = inputs.main {
            self.main.receive(now, message);
        }
        // A main MCU that has reset, such as for an update, begins its numbers
        // again. Only with safe power off and no fault: a reset while safe power
        // is on stays a fault until the next key cycle.
        if self.state == SupervisorState::Init && self.main.status(now) == HeartbeatStatus::Lost {
            self.main.wait_again(now, None);
        }
        if let Some(request) = inputs.torque_request {
            self.torque.receive(now, request);
        }
        if let Some(rpm) = inputs.motor_rpm {
            self.motor_rpm.set(now, rpm);
        }
        let conditions = DriveConditions {
            pedal_released: inputs.pedal_home || inputs.accelerator.is_below_released_limit(),
            brake_applied: inputs.brake1 || inputs.brake2,
            motor_rpm: self.motor_rpm.get(now).copied(),
        };
        // The filters run in every state, so a condition that started in
        // Init has its time counted once the supervisor is active.
        let accelerator = self.accelerator.update(now, &inputs.accelerator);
        let torque = self.torque.update(now, &conditions);
        let main = self.main.latest(now);
        let request = main.map(|main| main.safe_power_request);
        let direction_changed =
            main.is_some_and(|main| self.direction.update(main.direction, conditions.motor_rpm));

        // The first one present is the one that counts. Those that cut safe
        // power at once come before those that allow a stop.
        let fault = [
            (SupervisorFault::InterlockOpen, !inputs.interlock),
            (SupervisorFault::MainLost, request.is_none()),
            (
                SupervisorFault::TorqueRequestLost,
                !self.torque.is_fresh(now),
            ),
            (SupervisorFault::AcceleratorSignal, accelerator.signal),
            (SupervisorFault::AcceleratorSupply, accelerator.supply),
            (SupervisorFault::TorqueRequest, torque),
            (SupervisorFault::DirectionChange, direction_changed),
        ]
        .into_iter()
        .find_map(|(fault, present)| present.then_some(fault));

        // Nothing from the serial link counts here, so that the supervisor can be
        // updated whatever the main application is. With safe power on the
        // request is refused and forgotten.
        let reset = inputs.reset_requested && !self.has_safe_power();

        let next = match (self.state, fault) {
            (SupervisorState::Init, _)
                if !reset
                    && request == Some(true)
                    && self.may_activate(now, inputs, &conditions) =>
            {
                SupervisorState::Active
            }
            (SupervisorState::Init, _) => SupervisorState::Init,
            // With a release in the same step there is nothing left to stop.
            (SupervisorState::Active, Some(fault))
                if fault.allows_stop() && request == Some(true) =>
            {
                SupervisorState::Stopping(fault)
            }
            (SupervisorState::Active, Some(fault)) => SupervisorState::Fault(fault),
            (SupervisorState::Active, None) if request == Some(false) => SupervisorState::Init,
            (SupervisorState::Active, None) => SupervisorState::Active,
            (SupervisorState::Stopping(_), Some(fault)) if !fault.allows_stop() => {
                SupervisorState::Fault(fault)
            }
            (SupervisorState::Stopping(cause), _) if request == Some(false) => {
                SupervisorState::Fault(cause)
            }
            (SupervisorState::Stopping(_), _) if self.ignores_stop(now) => {
                SupervisorState::Fault(SupervisorFault::StopIgnored)
            }
            (SupervisorState::Stopping(_) | SupervisorState::Fault(_), _) => self.state,
        };
        if next != self.state {
            self.state = next;
            self.entered = now;
        }

        let safe_power = self.has_safe_power();
        // The main MCU switches the other three outputs of the chip, and
        // their loads are too small to measure, so they stay unknown.
        let on = Channels {
            out0: safe_power,
            ..Channels::default()
        };
        let high_side_select = self.high_side.step(now, on, inputs.high_side_sense);
        Outputs {
            safe_power,
            main_ev_can_standby: matches!(self.state, SupervisorState::Fault(fault) if fault.blames_main()),
            main_reset: false,
            high_side_select,
            safe_power_load: self.high_side.loads().out0,
            main: SupervisorToMain {
                header: self.main.send(),
                state: self.state,
                safe_power,
                interlock: inputs.interlock,
                accelerator: inputs.accelerator,
                firmware: self.firmware,
            },
            reset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::Direction;
    use ecu_core::{MillinewtonMetres, Millivolts};
    use proptest::prelude::*;
    use vcm_common::link::MainState;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    /// The accelerator at the pins for a healthy pedal at `position` per
    /// mille of its travel, with a 5 V supply.
    fn pedal(position: u32) -> Accelerator {
        let signal1 = 5_000 * (100 + position * 8 / 10) / 1000;
        Accelerator {
            signal1: Millivolts::new(signal1),
            signal2: Millivolts::new(5_000 - signal1),
            supply: Millivolts::new(5_000),
        }
        .at_pins()
    }

    /// What the main MCU sends on EV-CAN at one step.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Torque {
        /// A torque request with the next counter.
        Advancing,
        /// The last torque request again.
        Frozen,
        /// No torque request.
        Silent,
    }

    /// What the main MCU does at one step.
    #[derive(Debug, Clone, Copy)]
    struct Main {
        /// Whether its message reaches the supervisor.
        sends: bool,
        safe_power_request: bool,
        torque: Torque,
    }

    const REQUESTING: Main = Main {
        sends: true,
        safe_power_request: true,
        torque: Torque::Advancing,
    };
    const RELEASING: Main = Main {
        sends: true,
        safe_power_request: false,
        torque: Torque::Advancing,
    };
    const SILENT: Main = Main {
        sends: false,
        safe_power_request: false,
        torque: Torque::Silent,
    };

    /// The supervisor with the main MCU's end of the link. The main MCU
    /// receives every message the supervisor sends.
    struct Bench {
        supervisor: Supervisor,
        link: Link<SupervisorToMain>,
        from_supervisor: Option<SupervisorToMain>,
        /// The counter of the last torque request the main MCU sent.
        counter: u8,
        drive: Drive,
        /// Whether the home switch is closed. `None` while it follows ACCEL 1.
        pedal_home: Option<bool>,
        high_side_sense: Millivolts,
        reset_requested: bool,
    }

    /// What the checks of the main application look at, besides the pedal.
    #[derive(Debug, Clone, Copy, Default)]
    struct Drive {
        /// The requested torque in newton metres.
        torque: i16,
        direction: Direction,
        brake1: bool,
        brake2: bool,
        motor_rpm: Option<i16>,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                supervisor: Supervisor::new(ms(0)),
                link: Link::new(ms(0), None),
                from_supervisor: None,
                counter: 0,
                drive: Drive::default(),
                pedal_home: None,
                high_side_sense: Millivolts::ZERO,
                reset_requested: false,
            }
        }

        fn step(&mut self, now: u32, main: Main, interlock: bool, pedal: Accelerator) -> Outputs {
            if let Some(message) = self.from_supervisor {
                self.link.receive(ms(now), message);
            }
            let message = MainToSupervisor {
                header: self.link.send(),
                state: MainState::Ready,
                direction: self.drive.direction,
                safe_power_request: main.safe_power_request,
                accelerator: pedal,
            };
            let inputs = Inputs {
                interlock,
                accelerator: pedal,
                pedal_home: self
                    .pedal_home
                    .unwrap_or_else(|| pedal.is_below_released_limit()),
                brake1: self.drive.brake1,
                brake2: self.drive.brake2,
                main: main.sends.then_some(message),
                torque_request: self.torque_request(main.torque),
                motor_rpm: self.drive.motor_rpm,
                high_side_sense: self.high_side_sense,
                reset_requested: self.reset_requested,
            };
            let outputs = self.supervisor.step(ms(now), &inputs, &());
            self.from_supervisor = Some(outputs.main);
            outputs
        }

        /// The torque request the main MCU sends on EV-CAN this step.
        fn torque_request(&mut self, torque: Torque) -> Option<TorqueRequest> {
            if torque == Torque::Advancing {
                self.counter = (self.counter + 1) % 4;
            }
            (torque != Torque::Silent).then_some(TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(self.drive.torque),
                counter: self.counter,
            })
        }

        /// Steps every 10 ms from `from` up to and including `to`, and
        /// returns the outputs of the last step.
        fn run(
            &mut self,
            from: u32,
            to: u32,
            main: Main,
            interlock: bool,
            pedal: Accelerator,
        ) -> Outputs {
            let mut outputs = Outputs::default();
            for now in (from..=to).step_by(10) {
                outputs = self.step(now, main, interlock, pedal);
            }
            outputs
        }

        fn state(&self) -> SupervisorState {
            self.supervisor.state()
        }

        /// A supervisor that is active at 100 ms, with the link running.
        fn active() -> Self {
            let mut bench = Self::new();
            bench.run(0, 90, RELEASING, true, pedal(0));
            let outputs = bench.step(100, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), SupervisorState::Active);
            assert!(outputs.safe_power);
            bench
        }
    }

    #[test]
    fn it_starts_in_init_with_safe_power_off() {
        let mut bench = Bench::new();
        let outputs = bench.step(0, RELEASING, true, pedal(0));

        assert_eq!(bench.state(), SupervisorState::Init);
        assert!(!outputs.safe_power);
        assert!(!outputs.main_ev_can_standby);
        assert!(!outputs.main_reset);
    }

    #[test]
    fn init_to_active_on_a_safe_power_request() {
        let mut bench = Bench::new();
        bench.run(0, 90, RELEASING, true, pedal(0));
        let outputs = bench.step(100, REQUESTING, true, pedal(0));

        assert_eq!(bench.state(), SupervisorState::Active);
        assert!(outputs.safe_power);
        assert_eq!(outputs.main.state, SupervisorState::Active);
        assert!(outputs.main.safe_power);
    }

    /// The first message carries no echo, so it does not count.
    #[test]
    fn a_request_that_does_not_count_is_refused() {
        let mut bench = Bench::new();
        bench.step(0, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Init);

        bench.step(10, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn the_request_is_refused_while_the_interlock_is_open() {
        let mut bench = Bench::new();
        let outputs = bench.run(0, 1_000, REQUESTING, false, pedal(0));

        assert_eq!(bench.state(), SupervisorState::Init);
        assert!(!outputs.safe_power);

        bench.step(1_010, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn the_request_is_refused_while_the_pedal_is_pressed() {
        let mut bench = Bench::new();
        bench.run(0, 1_000, REQUESTING, true, pedal(130));
        assert_eq!(bench.state(), SupervisorState::Init);

        bench.step(1_010, REQUESTING, true, pedal(120));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// Both outputs drive a short between them equally, so they read as half
    /// travel.
    fn shorted_together() -> Accelerator {
        pedal(500)
    }

    /// A switch with a broken wire reads as open.
    #[test]
    fn the_request_is_refused_while_the_home_switch_is_open() {
        let mut bench = Bench::new();
        bench.pedal_home = Some(false);
        let outputs = bench.run(0, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Init);
        assert!(!outputs.safe_power);

        bench.pedal_home = Some(true);
        bench.step(1_010, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// The lever is at its stop. It has moved on the shaft, or the signals are
    /// shorted together.
    #[test]
    fn the_request_is_refused_while_accel_1_is_high_with_the_switch_closed() {
        for readings in [pedal(130), shorted_together()] {
            let mut bench = Bench::new();
            bench.pedal_home = Some(true);
            bench.run(0, 1_000, REQUESTING, true, readings);
            assert_eq!(bench.state(), SupervisorState::Init, "{readings:?}");
        }
    }

    /// An open ACCEL 1 wire reads 0 V, below the released window.
    #[test]
    fn the_request_is_refused_while_the_accelerator_is_implausible() {
        let open_signal = Accelerator {
            signal1: Millivolts::ZERO,
            ..pedal(0)
        };
        let low_supply = Accelerator {
            signal1: Millivolts::new(400),
            signal2: Millivolts::new(3_600),
            supply: Millivolts::new(4_000),
        }
        .at_pins();
        for readings in [open_signal, low_supply] {
            let mut bench = Bench::new();
            bench.step(0, REQUESTING, true, readings);
            bench.step(10, REQUESTING, true, readings);
            assert_eq!(bench.state(), SupervisorState::Init, "{readings:?}");
        }
    }

    /// Faults in Init refuse the request but do not latch.
    #[test]
    fn a_fault_condition_in_init_does_not_latch() {
        let mut bench = Bench::new();
        bench.run(0, 500, SILENT, false, Accelerator::default());
        assert_eq!(bench.state(), SupervisorState::Init);

        bench.run(510, 520, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn active_to_init_when_the_main_application_releases_safe_power() {
        let mut bench = Bench::active();
        let outputs = bench.step(110, RELEASING, true, pedal(0));

        assert_eq!(bench.state(), SupervisorState::Init);
        assert!(!outputs.safe_power);
        assert!(!outputs.main_ev_can_standby);

        bench.step(120, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// A pedal pressed while active is normal driving.
    #[test]
    fn a_pressed_pedal_keeps_the_supervisor_active() {
        let mut bench = Bench::active();
        let outputs = bench.run(110, 2_000, REQUESTING, true, pedal(1000));

        assert_eq!(bench.state(), SupervisorState::Active);
        assert!(outputs.safe_power);
    }

    #[test]
    fn an_open_interlock_faults_at_once() {
        let mut bench = Bench::active();
        let outputs = bench.step(110, REQUESTING, false, pedal(0));

        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::InterlockOpen)
        );
        assert!(!outputs.safe_power);
        assert!(!outputs.main_ev_can_standby);
    }

    #[test]
    fn a_silent_main_application_is_lost_after_100_ms() {
        let mut bench = Bench::active();
        bench.run(110, 190, SILENT, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);

        let outputs = bench.step(200, SILENT, true, pedal(0));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::MainLost)
        );
        assert!(!outputs.safe_power);
        assert!(outputs.main_ev_can_standby);
    }

    /// The main MCU still sends, but no longer receives: its echo stays at
    /// the last message it got.
    #[test]
    fn a_main_application_that_does_not_receive_is_lost() {
        let mut bench = Bench::active();
        // The main MCU receives the supervisor's message of 100 ms, and
        // nothing after it. Its first message echoes that one and counts.
        if let Some(message) = bench.from_supervisor {
            bench.link.receive(ms(110), message);
        }
        let header = bench.link.send();
        let echo = header.echo;
        let mut sequence = header.sequence;
        let mut deaf = |now: u32, bench: &mut Bench| {
            sequence = sequence.next();
            let message = MainToSupervisor {
                header: vcm_common::link::Header { sequence, echo },
                safe_power_request: true,
                ..MainToSupervisor::default()
            };
            let torque_request = bench.torque_request(Torque::Advancing);
            bench.supervisor.step(
                ms(now),
                &Inputs {
                    interlock: true,
                    accelerator: pedal(0),
                    main: Some(message),
                    torque_request,
                    ..Inputs::default()
                },
                &(),
            )
        };

        for now in (110..=200).step_by(10) {
            deaf(now, &mut bench);
        }
        assert_eq!(bench.state(), SupervisorState::Active);
        deaf(210, &mut bench);
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::MainLost)
        );
    }

    #[test]
    fn a_faulty_accelerator_signal_asks_for_a_stop_after_100_ms() {
        let open = Accelerator {
            signal2: Millivolts::ZERO,
            ..pedal(0)
        };
        let mut bench = Bench::active();
        bench.run(110, 200, REQUESTING, true, open);
        assert_eq!(bench.state(), SupervisorState::Active);

        let outputs = bench.step(210, REQUESTING, true, open);
        assert_eq!(
            bench.state(),
            SupervisorState::Stopping(SupervisorFault::AcceleratorSignal)
        );
        assert_eq!(outputs.main.state, bench.state());
        assert!(outputs.safe_power);
        assert!(!outputs.main_ev_can_standby);
    }

    #[test]
    fn a_faulty_accelerator_supply_asks_for_a_stop_after_100_ms() {
        let high = Accelerator {
            signal1: Millivolts::new(560),
            signal2: Millivolts::new(5_040),
            supply: Millivolts::new(5_600),
        }
        .at_pins();
        let mut bench = Bench::active();
        bench.run(110, 200, REQUESTING, true, high);
        assert_eq!(bench.state(), SupervisorState::Active);

        bench.step(210, REQUESTING, true, high);
        assert_eq!(
            bench.state(),
            SupervisorState::Stopping(SupervisorFault::AcceleratorSupply)
        );
    }

    /// A main MCU that resends one torque request, or sends none, while it
    /// still runs the link.
    #[test]
    fn the_request_is_refused_without_advancing_torque_requests() {
        for torque in [Torque::Frozen, Torque::Silent] {
            let main = Main {
                torque,
                ..REQUESTING
            };
            let mut bench = Bench::new();
            bench.run(0, 1_000, main, true, pedal(0));
            assert_eq!(bench.state(), SupervisorState::Init, "{torque:?}");

            // After silence, the first request has nothing to compare with.
            bench.run(1_010, 1_020, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), SupervisorState::Active, "{torque:?}");
        }
    }

    #[test]
    fn a_frozen_torque_counter_faults_after_100_ms() {
        let frozen = Main {
            torque: Torque::Frozen,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, frozen, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);

        let outputs = bench.step(200, frozen, true, pedal(0));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::TorqueRequestLost)
        );
        assert!(!outputs.safe_power);
        assert!(outputs.main_ev_can_standby);
    }

    #[test]
    fn missing_torque_requests_fault_after_100_ms() {
        let silent = Main {
            torque: Torque::Silent,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, silent, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);

        bench.step(200, silent, true, pedal(0));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::TorqueRequestLost)
        );
    }

    /// Requests that stop advancing for less than the timeout.
    #[test]
    fn a_short_freeze_does_not_fault() {
        let frozen = Main {
            torque: Torque::Frozen,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, frozen, true, pedal(0));
        bench.run(200, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    const TORQUE_FAULT: SupervisorState = SupervisorState::Stopping(SupervisorFault::TorqueRequest);

    #[test]
    fn torque_with_the_pedal_released_asks_for_a_stop_after_200_ms() {
        let mut bench = Bench::active();
        bench.drive.torque = 11;
        bench.run(110, 300, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);

        let outputs = bench.step(310, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), TORQUE_FAULT);
        assert!(outputs.safe_power);
        assert!(!outputs.main_ev_can_standby);
    }

    /// ACCEL 1 says that the pedal is pressed, but the lever is at its stop.
    /// This is also a home switch whose wire is shorted to ground.
    #[test]
    fn a_closed_home_switch_counts_as_a_released_pedal() {
        for readings in [pedal(130), shorted_together(), pedal(1_000)] {
            let mut bench = Bench::active();
            bench.pedal_home = Some(true);
            bench.run(110, 1_000, REQUESTING, true, readings);
            assert_eq!(bench.state(), SupervisorState::Active);

            bench.drive.torque = 11;
            bench.run(1_010, 1_200, REQUESTING, true, readings);
            assert_eq!(bench.state(), SupervisorState::Active);
            bench.step(1_210, REQUESTING, true, readings);
            assert_eq!(bench.state(), TORQUE_FAULT, "{readings:?}");
        }
    }

    /// The wire breaks while the car drives. It drives on, and the pedal is
    /// still released when ACCEL 1 says so.
    #[test]
    fn an_open_home_switch_is_no_fault_while_driving() {
        let mut bench = Bench::active();
        bench.pedal_home = Some(false);
        bench.drive = Drive {
            torque: 150,
            motor_rpm: Some(3_000),
            ..Drive::default()
        };
        bench.run(110, 1_000, REQUESTING, true, pedal(800));
        bench.drive.torque = -25;
        let outputs = bench.run(1_010, 3_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
        assert!(outputs.safe_power);

        bench.drive.torque = 11;
        bench.run(3_010, 3_210, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), TORQUE_FAULT);
    }

    /// The switch opens before ACCEL 1 reaches the released limit, and closes
    /// after it on the way back.
    #[test]
    fn a_normal_press_and_release_is_no_fault() {
        let mut bench = Bench::active();
        bench.drive.motor_rpm = Some(3_000);
        let mut now = 110;
        let press = (0..1_001).step_by(20);
        for travel in press.clone().chain(press.rev()) {
            bench.pedal_home = Some(travel < 40);
            bench.drive.torque = if travel >= 125 { 150 } else { 0 };
            bench.step(now, REQUESTING, true, pedal(travel));
            now += 10;
        }
        bench.run(now, now + 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// One closed switch is enough, so a pair that disagrees counts as
    /// braking.
    #[test]
    fn torque_with_either_brake_switch_closed_faults() {
        for (brake1, brake2) in [(true, false), (false, true), (true, true)] {
            let mut bench = Bench::active();
            bench.drive = Drive {
                torque: 100,
                motor_rpm: Some(3_000),
                ..Drive::default()
            };
            bench.run(110, 1_000, REQUESTING, true, pedal(500));
            assert_eq!(bench.state(), SupervisorState::Active);

            bench.drive.brake1 = brake1;
            bench.drive.brake2 = brake2;
            bench.run(1_010, 1_200, REQUESTING, true, pedal(500));
            assert_eq!(bench.state(), SupervisorState::Active);
            bench.step(1_210, REQUESTING, true, pedal(500));
            assert_eq!(bench.state(), TORQUE_FAULT, "{brake1} {brake2}");
        }
    }

    #[test]
    fn torque_above_the_ceiling_faults_with_the_pedal_pressed() {
        for (torque, state) in [
            (210, SupervisorState::Active),
            (211, TORQUE_FAULT),
            (-210, SupervisorState::Active),
            (-211, TORQUE_FAULT),
        ] {
            let mut bench = Bench::active();
            bench.drive.torque = torque;
            bench.run(110, 310, REQUESTING, true, pedal(1000));
            assert_eq!(bench.state(), state, "{torque} Nm");
        }
    }

    /// The driver lifts off at speed and brakes, and the request falls to
    /// regeneration within the 200 ms.
    #[test]
    fn lifting_off_and_braking_is_no_fault() {
        let mut bench = Bench::active();
        bench.drive = Drive {
            torque: 200,
            motor_rpm: Some(4_000),
            ..Drive::default()
        };
        bench.run(110, 1_000, REQUESTING, true, pedal(1000));
        bench.run(1_010, 1_160, REQUESTING, true, pedal(0));
        bench.drive.torque = -40;
        bench.drive.brake1 = true;
        bench.drive.brake2 = true;
        bench.run(1_170, 5_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// Without a speed the car counts as standing, and regeneration then as
    /// accelerating torque.
    #[test]
    fn regeneration_faults_when_the_speed_is_lost() {
        let mut bench = Bench::active();
        bench.drive = Drive {
            torque: -40,
            motor_rpm: Some(3_000),
            ..Drive::default()
        };
        bench.run(110, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);

        // The last speed is used for 100 ms, and then the 200 ms run.
        bench.drive.motor_rpm = None;
        bench.run(1_010, 1_290, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
        bench.step(1_300, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), TORQUE_FAULT);
    }

    #[test]
    fn the_request_is_refused_while_the_torque_is_outside_the_limits() {
        let mut bench = Bench::new();
        bench.drive.torque = 11;
        bench.run(0, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Init);

        bench.drive.torque = 0;
        bench.step(1_010, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    const DIRECTION_FAULT: SupervisorState =
        SupervisorState::Stopping(SupervisorFault::DirectionChange);

    /// From D to R by way of neutral while the car rolls forward, as slowly
    /// as the main application may accept R and too fast.
    #[test]
    fn a_direction_change_while_the_car_moves_faults_at_once() {
        for (rpm, state) in [(500, SupervisorState::Active), (501, DIRECTION_FAULT)] {
            let mut bench = Bench::active();
            bench.drive.direction = Direction::Drive;
            bench.drive.motor_rpm = Some(rpm);
            bench.run(110, 1_000, REQUESTING, true, pedal(500));
            bench.drive.direction = Direction::Neutral;
            bench.run(1_010, 2_000, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), SupervisorState::Active);

            bench.drive.direction = Direction::Reverse;
            bench.step(2_010, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), state, "{rpm} rpm");
        }
    }

    /// The last speed is used for 100 ms, and after that the car may be
    /// moving.
    #[test]
    fn a_direction_change_without_a_speed_faults() {
        for (lost_for, state) in [(90, SupervisorState::Active), (100, DIRECTION_FAULT)] {
            let mut bench = Bench::active();
            bench.drive.direction = Direction::Drive;
            bench.drive.motor_rpm = Some(0);
            bench.run(110, 1_000, REQUESTING, true, pedal(0));

            bench.drive.motor_rpm = None;
            bench.run(1_010, 990 + lost_for, REQUESTING, true, pedal(0));
            bench.drive.direction = Direction::Reverse;
            bench.step(1_000 + lost_for, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), state, "{lost_for} ms");
        }
    }

    /// With safe power off nothing latches, and a new activation does not
    /// bring the change back.
    #[test]
    fn a_direction_change_in_init_does_not_latch() {
        let mut bench = Bench::new();
        bench.drive.motor_rpm = Some(3_000);
        bench.drive.direction = Direction::Drive;
        bench.run(0, 100, RELEASING, true, pedal(0));
        bench.drive.direction = Direction::Reverse;
        bench.run(110, 200, RELEASING, true, pedal(0));
        bench.run(210, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    /// An active supervisor that asks for a stop at `at`, for each fault that
    /// allows one, and the pedal that goes on after that.
    fn stopping() -> [(Bench, u32, SupervisorFault, Accelerator); 4] {
        let open = Accelerator {
            signal2: Millivolts::ZERO,
            ..pedal(0)
        };
        let high = Accelerator {
            signal1: Millivolts::new(560),
            signal2: Millivolts::new(5_040),
            supply: Millivolts::new(5_600),
        }
        .at_pins();

        let driving = |drive: Drive| {
            let mut bench = Bench::active();
            bench.drive = drive;
            bench
        };
        let mut signal = driving(Drive::default());
        signal.run(110, 210, REQUESTING, true, open);
        let mut supply = driving(Drive::default());
        supply.run(110, 210, REQUESTING, true, high);
        let mut torque = driving(Drive {
            torque: 50,
            ..Drive::default()
        });
        torque.run(110, 310, REQUESTING, true, pedal(0));
        let mut direction = driving(Drive {
            direction: Direction::Drive,
            motor_rpm: Some(3_000),
            ..Drive::default()
        });
        direction.step(110, REQUESTING, true, pedal(500));
        direction.drive.direction = Direction::Reverse;
        direction.step(120, REQUESTING, true, pedal(500));

        let benches = [
            (signal, 210, SupervisorFault::AcceleratorSignal, open),
            (supply, 210, SupervisorFault::AcceleratorSupply, high),
            (torque, 310, SupervisorFault::TorqueRequest, pedal(0)),
            (direction, 120, SupervisorFault::DirectionChange, pedal(500)),
        ];
        for (bench, _, fault, _) in &benches {
            assert_eq!(bench.state(), SupervisorState::Stopping(*fault));
        }
        benches
    }

    /// The torque is gone within 100 ms and safe power is released before
    /// 1.5 s, while the cause is still there.
    #[test]
    fn a_main_application_that_stops_opens_the_contactors_itself() {
        for (mut bench, at, fault, pedal) in stopping() {
            let outputs = bench.run(at + 10, at + 90, REQUESTING, true, pedal);
            assert!(outputs.safe_power, "{fault:?}");
            bench.drive.torque = 0;
            let outputs = bench.run(at + 100, at + 1_490, REQUESTING, true, pedal);
            assert_eq!(bench.state(), SupervisorState::Stopping(fault));
            assert!(outputs.safe_power);
            assert!(!outputs.main_ev_can_standby);

            let outputs = bench.step(at + 1_500, RELEASING, true, pedal);
            assert_eq!(bench.state(), SupervisorState::Fault(fault));
            assert!(!outputs.safe_power);
            assert!(!outputs.main_ev_can_standby);

            let outputs = bench.run(at + 1_510, at + 5_000, REQUESTING, true, pedal);
            assert_eq!(bench.state(), SupervisorState::Fault(fault));
            assert!(!outputs.safe_power);
        }
    }

    const STOP_IGNORED: SupervisorState = SupervisorState::Fault(SupervisorFault::StopIgnored);

    #[test]
    fn torque_that_stays_100_ms_after_the_stop_cuts_safe_power() {
        for torque in [11, -11] {
            for (mut bench, at, fault, pedal) in stopping() {
                bench.drive.torque = torque;
                bench.run(at + 10, at + 90, REQUESTING, true, pedal);
                assert_eq!(bench.state(), SupervisorState::Stopping(fault));

                let outputs = bench.step(at + 100, REQUESTING, true, pedal);
                assert_eq!(bench.state(), STOP_IGNORED, "{fault:?} {torque}");
                assert!(!outputs.safe_power);
                assert!(outputs.main_ev_can_standby);
            }
        }
    }

    #[test]
    fn torque_that_comes_back_during_a_stop_cuts_safe_power() {
        for (mut bench, at, _, pedal) in stopping() {
            bench.drive.torque = 0;
            bench.run(at + 10, at + 500, REQUESTING, true, pedal);
            bench.drive.torque = 11;
            bench.step(at + 510, REQUESTING, true, pedal);
            assert_eq!(bench.state(), STOP_IGNORED);
        }
    }

    #[test]
    fn a_stop_that_takes_more_than_1_5_s_cuts_safe_power() {
        for (mut bench, at, fault, pedal) in stopping() {
            bench.drive.torque = 0;
            bench.run(at + 10, at + 1_490, REQUESTING, true, pedal);
            assert_eq!(bench.state(), SupervisorState::Stopping(fault));

            let outputs = bench.step(at + 1_500, REQUESTING, true, pedal);
            assert_eq!(bench.state(), STOP_IGNORED);
            assert!(!outputs.safe_power);
            assert!(outputs.main_ev_can_standby);
        }
    }

    /// The stop goes on when its cause goes away.
    #[test]
    fn a_stop_is_not_taken_back() {
        for (mut bench, at, fault, _) in stopping() {
            bench.drive = Drive::default();
            bench.run(at + 10, at + 1_000, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), SupervisorState::Stopping(fault));
        }
    }

    #[test]
    fn a_fault_that_allows_no_stop_cuts_safe_power_during_one() {
        for (mut bench, at, _, pedal) in stopping() {
            bench.drive.torque = 0;
            let outputs = bench.step(at + 10, REQUESTING, false, pedal);
            assert_eq!(
                bench.state(),
                SupervisorState::Fault(SupervisorFault::InterlockOpen)
            );
            assert!(!outputs.safe_power);
        }
        for (torque, sends, fault) in [
            (Torque::Advancing, false, SupervisorFault::MainLost),
            (Torque::Frozen, true, SupervisorFault::TorqueRequestLost),
        ] {
            let main = Main {
                sends,
                torque,
                ..REQUESTING
            };
            for (mut bench, at, _, pedal) in stopping() {
                bench.drive.torque = 0;
                bench.run(at + 10, at + 90, main, true, pedal);
                assert!(matches!(bench.state(), SupervisorState::Stopping(_)));
                let outputs = bench.step(at + 100, main, true, pedal);
                assert_eq!(bench.state(), SupervisorState::Fault(fault));
                assert!(!outputs.safe_power);
                assert!(outputs.main_ev_can_standby);
            }
        }
    }

    /// Two faults in one step: the one that cuts at once wins.
    #[test]
    fn a_fault_that_allows_no_stop_wins_over_one_that_does() {
        let mut bench = Bench::active();
        bench.drive.direction = Direction::Drive;
        bench.drive.motor_rpm = Some(3_000);
        bench.step(110, REQUESTING, true, pedal(500));
        bench.drive.direction = Direction::Reverse;
        bench.step(120, REQUESTING, false, pedal(500));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::InterlockOpen)
        );
    }

    #[test]
    fn ev_can_messages_land_in_their_fields() {
        let request = TorqueRequest {
            torque: MillinewtonMetres::from_newton_metres(20),
            counter: 1,
        };
        let status = |rpm| {
            Message::InverterStatus(InverterStatus {
                rpm,
                ..InverterStatus::default()
            })
        };
        let mut inputs = Inputs::default();
        for message in [
            Message::TorqueRequest(request),
            status(Some(500)),
            status(Some(-600)),
            status(None),
            Message::VcmKeepalive2,
        ] {
            inputs.receive_ev_can(message);
        }

        assert_eq!(
            inputs,
            Inputs {
                torque_request: Some(request),
                motor_rpm: Some(-600),
                ..Inputs::default()
            }
        );
    }

    /// A fault and a release in the same step: the fault wins.
    #[test]
    fn a_fault_wins_over_a_release() {
        let mut bench = Bench::active();
        bench.step(110, RELEASING, false, pedal(0));

        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::InterlockOpen)
        );
    }

    #[test]
    fn an_intermittent_fault_latches() {
        let mut bench = Bench::active();
        bench.step(110, REQUESTING, false, pedal(0));
        let outputs = bench.run(120, 5_000, REQUESTING, true, pedal(0));

        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::InterlockOpen)
        );
        assert!(!outputs.safe_power);
    }

    #[test]
    fn a_latched_fault_stays_through_a_release_and_a_new_request() {
        let mut bench = Bench::active();
        bench.run(110, 200, SILENT, true, pedal(0));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::MainLost)
        );

        bench.run(210, 1_000, RELEASING, true, pedal(0));
        let outputs = bench.run(1_010, 2_000, REQUESTING, true, pedal(0));
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::MainLost)
        );
        assert!(!outputs.safe_power);
        assert!(outputs.main_ev_can_standby);
        assert_eq!(
            outputs.main.state,
            SupervisorState::Fault(SupervisorFault::MainLost)
        );
    }

    /// The main MCU starts again, with a link of its own.
    fn reset_main(bench: &mut Bench, now: u32) {
        bench.link = Link::new(ms(now), None);
        bench.from_supervisor = None;
    }

    #[test]
    fn a_main_application_that_resets_in_init_can_activate_again() {
        let mut bench = Bench::active();
        bench.run(110, 200, RELEASING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Init);
        bench.run(210, 900, SILENT, true, pedal(0));

        reset_main(&mut bench, 910);
        let outputs = bench.run(910, 1_000, RELEASING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Init);
        assert!(!outputs.safe_power);
        bench.step(1_010, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn a_main_application_that_resets_in_active_stays_a_fault() {
        let mut bench = Bench::active();
        bench.run(110, 900, SILENT, true, pedal(0));
        reset_main(&mut bench, 910);
        for now in (910..3_000).step_by(10) {
            let outputs = bench.step(now, REQUESTING, true, pedal(0));
            assert_eq!(
                bench.state(),
                SupervisorState::Fault(SupervisorFault::MainLost)
            );
            assert!(!outputs.safe_power);
        }
    }

    /// A step with a request to reset the supervisor.
    fn request_reset(bench: &mut Bench, now: u32, main: Main, interlock: bool) -> Outputs {
        bench.reset_requested = true;
        let outputs = bench.step(now, main, interlock, pedal(0));
        bench.reset_requested = false;
        outputs
    }

    #[test]
    fn only_a_reset_request_for_the_supervisor_counts() {
        let mut inputs = Inputs::default();
        for node in (0..16).filter_map(NodeId::new) {
            inputs.receive_boot(&BootFrame::catch(node));
            if node != NodeId::VCM_SUPERVISOR {
                inputs.receive_boot(&BootFrame::reset_request(node));
            }
        }
        assert_eq!(inputs, Inputs::default());

        inputs.receive_boot(&BootFrame::reset_request(NodeId::VCM_SUPERVISOR));
        assert!(inputs.reset_requested);
    }

    #[test]
    fn a_reset_request_is_accepted_in_init() {
        let mut bench = Bench::new();
        let outputs = bench.run(0, 200, RELEASING, true, pedal(0));
        assert!(!outputs.reset);

        let outputs = request_reset(&mut bench, 210, RELEASING, true);
        assert!(outputs.reset);
        assert!(!outputs.safe_power);
    }

    /// The decoder drops the messages of a main application with another link
    /// version, so the supervisor sees the same as from one that never sends. The
    /// main MCU is on EV-CAN from the first step, to forward the update.
    #[test]
    fn an_update_needs_nothing_from_the_serial_link() {
        let mut bench = Bench::new();
        for now in (0..2_000).step_by(10) {
            let outputs = bench.step(now, SILENT, true, pedal(0));
            assert!(!outputs.main_ev_can_standby);
            assert!(!outputs.main_reset);
        }
        let outputs = request_reset(&mut bench, 2_000, SILENT, true);
        assert!(outputs.reset);
        assert!(!outputs.main_ev_can_standby);
    }

    #[test]
    fn a_reset_request_in_active_is_refused_and_forgotten() {
        let mut bench = Bench::active();
        let outputs = request_reset(&mut bench, 110, REQUESTING, true);
        assert!(!outputs.reset);
        assert!(outputs.safe_power);
        // Also in the step that turns safe power off.
        let outputs = request_reset(&mut bench, 120, RELEASING, true);
        assert!(!outputs.reset);
        assert_eq!(bench.state(), SupervisorState::Init);

        for now in (130..1_000).step_by(10) {
            assert!(!bench.step(now, RELEASING, true, pedal(0)).reset);
        }
    }

    #[test]
    fn a_reset_request_while_stopping_is_refused() {
        let mut bench = Bench::active();
        bench.run(110, 300, REQUESTING, true, Accelerator::default());
        assert!(matches!(bench.state(), SupervisorState::Stopping(_)));
        bench.reset_requested = true;
        let outputs = bench.step(310, REQUESTING, true, Accelerator::default());
        assert!(!outputs.reset);
        assert!(outputs.safe_power);
    }

    #[test]
    fn a_reset_request_is_accepted_in_fault() {
        let mut bench = Bench::active();
        // Refused in the step that finds the fault, in which safe power was on.
        assert!(!request_reset(&mut bench, 110, REQUESTING, false).reset);
        assert_eq!(
            bench.state(),
            SupervisorState::Fault(SupervisorFault::InterlockOpen)
        );
        let outputs = request_reset(&mut bench, 120, SILENT, false);
        assert!(outputs.reset);
        assert!(!outputs.safe_power);
    }

    #[test]
    fn a_reset_request_wins_over_an_activation_in_the_same_step() {
        let mut bench = Bench::new();
        bench.run(0, 90, RELEASING, true, pedal(0));
        let outputs = request_reset(&mut bench, 100, REQUESTING, true);
        assert!(outputs.reset);
        assert!(!outputs.safe_power);
        assert_eq!(bench.state(), SupervisorState::Init);
        // Without the request this is the step that activates, see
        // `Bench::active`.
        bench.step(110, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn a_reset_clears_the_fault() {
        let mut bench = Bench::active();
        bench.step(110, REQUESTING, false, pedal(0));
        assert!(matches!(bench.state(), SupervisorState::Fault(_)));

        let mut bench = Bench::new();
        bench.run(0, 10, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), SupervisorState::Active);
    }

    #[test]
    fn the_reactions_follow_the_wiki_page() {
        for (fault, allows_stop, blames_main) in [
            (SupervisorFault::InterlockOpen, false, false),
            (SupervisorFault::MainLost, false, true),
            (SupervisorFault::TorqueRequestLost, false, true),
            (SupervisorFault::AcceleratorSignal, true, false),
            (SupervisorFault::AcceleratorSupply, true, false),
            (SupervisorFault::TorqueRequest, true, false),
            (SupervisorFault::DirectionChange, true, false),
            (SupervisorFault::StopIgnored, false, true),
        ] {
            assert_eq!(fault.allows_stop(), allows_stop, "{fault:?}");
            assert_eq!(fault.blames_main(), blames_main, "{fault:?}");
        }
    }

    #[test]
    fn the_message_to_the_main_mcu_carries_the_inputs() {
        let mut bench = Bench::new();
        let outputs = bench.step(0, RELEASING, false, pedal(500));

        assert_eq!(outputs.main.state, SupervisorState::Init);
        assert!(!outputs.main.safe_power);
        assert!(!outputs.main.interlock);
        assert_eq!(outputs.main.accelerator, pedal(500));
    }

    /// One step of arbitrary inputs: whether the main MCU's message
    /// arrives, what it requests, the interlock, and the readings at the
    /// pins. Most readings are a healthy pedal, so the supervisor gets to
    /// Active often.
    /// One output of the chip in each step. Only SAFE PWR gets a load.
    #[test]
    fn the_load_on_safe_power_is_read_after_the_inrush() {
        let mut bench = Bench::active();
        bench.high_side_sense = Millivolts::new(2_500);
        let outputs = bench.run(110, 290, REQUESTING, true, pedal(0));
        assert_eq!(outputs.safe_power_load, Load::Unknown);

        let mut selected = vec![];
        for now in (300..340).step_by(10) {
            let outputs = bench.step(now, REQUESTING, true, pedal(0));
            selected.push(outputs.high_side_select);
        }
        for channel in [Channel::Out0, Channel::Out1, Channel::Out2, Channel::Out3] {
            assert!(selected.contains(&channel), "{channel:?}");
        }

        let outputs = bench.step(340, REQUESTING, true, pedal(0));
        assert_eq!(outputs.safe_power_load, Load::Overload);
    }

    #[test]
    fn an_overload_on_safe_power_is_no_fault() {
        let mut bench = Bench::active();
        bench.high_side_sense = Millivolts::new(3_300);
        let outputs = bench.run(110, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(outputs.safe_power_load, Load::Overload);
        assert_eq!(bench.state(), SupervisorState::Active);

        let outputs = bench.step(1_010, RELEASING, true, pedal(0));
        assert_eq!(outputs.safe_power_load, Load::Unknown);
    }

    fn arbitrary_step() -> impl Strategy<Value = (Main, bool, Accelerator)> {
        let torque = prop_oneof![
            3 => Just(Torque::Advancing),
            1 => Just(Torque::Frozen),
            1 => Just(Torque::Silent),
        ];
        let main = (any::<bool>(), any::<bool>(), torque).prop_map(
            |(sends, safe_power_request, torque)| Main {
                sends,
                safe_power_request,
                torque,
            },
        );
        let accelerator = prop_oneof![
            3 => (0..=1000u32).prop_map(pedal),
            1 => (0..=3_300u32, 0..=3_300u32, 0..=3_300u32).prop_map(|(a, b, c)| Accelerator {
                signal1: Millivolts::new(a),
                signal2: Millivolts::new(b),
                supply: Millivolts::new(c),
            }),
        ];
        (main, prop::bool::weighted(0.9), accelerator)
    }

    proptest! {
        #[test]
        fn safe_power_is_never_on_with_the_interlock_open(
            steps in prop::collection::vec(
                (arbitrary_step(), prop::bool::weighted(0.1)),
                1..200,
            ),
        ) {
            let mut bench = Bench::new();
            for (index, (step, reset_requested)) in steps.into_iter().enumerate() {
                let (main, interlock, accelerator) = step;
                bench.reset_requested = reset_requested;
                let now = u32::try_from(index).unwrap() * 10;
                let outputs = bench.step(now, main, interlock, accelerator);
                prop_assert!(interlock || !outputs.safe_power);
                prop_assert_eq!(
                    outputs.safe_power,
                    matches!(bench.state(), SupervisorState::Active | SupervisorState::Stopping(_))
                );
                prop_assert!(!outputs.main_reset);
                prop_assert!(!(outputs.reset && outputs.safe_power));
                prop_assert!(reset_requested || !outputs.reset);
            }
        }

        /// Whatever happens before, safe power is off once the driver has
        /// braked for 300 ms against accelerating torque: 200 ms until it is
        /// a fault, and 100 ms for the main application to stop.
        #[test]
        fn safe_power_goes_off_when_braking_does_not_stop_the_torque(
            steps in prop::collection::vec(arbitrary_step(), 1..100),
            torque in 11..=500i16,
            motor_rpm in prop_oneof![Just(None), (0..=16_000i16).prop_map(Some)],
            forward in any::<bool>(),
        ) {
            let mut bench = Bench::new();
            let mut now = 0;
            for (main, interlock, accelerator) in steps {
                bench.step(now, main, interlock, accelerator);
                now += 10;
            }
            let sign = if forward { 1 } else { -1 };
            bench.drive = Drive {
                torque: sign * torque,
                brake1: true,
                brake2: false,
                motor_rpm: motor_rpm.map(|rpm| sign * rpm),
                ..Drive::default()
            };
            let outputs = bench.run(now, now + 300, REQUESTING, true, pedal(500));
            prop_assert!(!outputs.safe_power);
        }
    }
}
