//! The main application's state and its step function.

use crate::config::Config;
use crate::contactors::{Conditions, ContactorSequence, Pack, SAFE_POWER_OFF, State, WAKE_TIMEOUT};
use crate::direction::{DirectionSelector, ShiftConditions};
use crate::driver::{AcceleratorCheck, BrakeCheck, HomeSwitchCheck};
use crate::fault::{Fault, Faults, Reaction};
use crate::fault_log::NewFault;
use crate::inputs::{Inputs, Received, ReceivedBms};
use crate::odometer::Odometer;
use crate::outputs::{EvCanFrames, Outputs, Pins, SLOW_KEEPALIVE_PERIOD};
use crate::proximity::ProximityPilot;
use crate::report::FaultReporter;
use crate::service::{Gateway, Job, ServiceMode};
use crate::shutdown::Shutdown;
use crate::status::{Status, StatusTurn};
use crate::stop_lamps::{Braking, StopLamps};
use crate::torque::battery::BatteryLimits;
use crate::torque::{Drive, TorqueControl};
use crate::vehicle::{PowerHold, Vehicle, VehicleConditions};
use aphid_can::{
    BmsMeasurements, BmsStatus, CurrentLimit, Direction, Feed, Message, Numbered, vcm as live,
};
use ecu_core::{
    Application, Debounce, Distance, Duration, Fraction, Heartbeat, HeartbeatStatus, Instant,
    Milliamperes, MillinewtonMetres, Timeout,
};
use ev_can::{InverterStatus, TorqueRequest};
use vcm_common::high_side::HighSideSense;
use vcm_common::link::{Link, MainState, MainToSupervisor, SupervisorToMain};
use vcm_common::power::{B_PLUS_DIVIDER, SAFE_POWER_DIVIDER};

/// How long a unit on CAN may be silent: each BMS and the inverter. The
/// supervisor has [`vcm_common::link::LINK_TIMEOUT`].
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(100);
/// How long each BMS has after wake to send its first status and
/// measurements.
pub const BMS_FIRST_STATUS: Duration = WAKE_TIMEOUT;
/// How long the supervisor has after wake until its first message counts. Its
/// bootloader waits longer than that of the main MCU. Nothing closes before
/// that message, see [`Conditions::supervisor_present`].
pub const SUPERVISOR_FIRST_MESSAGE: Duration = Duration::from_secs(1);
/// How long the key has to be off before the contactors open, so that a worn
/// key switch does not open them while the car drives.
pub const KEY_OFF_DELAY: Duration = Duration::from_millis(100);

/// The messages from one BMS. The VCM needs both kinds, so the BMS is lost
/// when either stops. A message with the alive counter of the one before it
/// counts as missing.
#[derive(Debug, Clone)]
struct BmsLink {
    status: Feed<BmsStatus>,
    measurements: Feed<BmsMeasurements>,
}

impl BmsLink {
    const fn new(now: Instant) -> Self {
        Self {
            status: Feed::new(now, Some(BMS_FIRST_STATUS), HEARTBEAT_TIMEOUT),
            measurements: Feed::new(now, Some(BMS_FIRST_STATUS), HEARTBEAT_TIMEOUT),
        }
    }

    fn receive(&mut self, now: Instant, received: &ReceivedBms) {
        if let Some(status) = received.status {
            self.status.receive(now, status);
        }
        if let Some(measurements) = received.measurements {
            self.measurements.receive(now, measurements);
        }
    }

    /// The last messages, while the BMS is present at `now`.
    fn pack(&self, now: Instant) -> Option<Pack> {
        Some(Pack {
            status: *self.status.latest(now)?,
            measurements: *self.measurements.latest(now)?,
        })
    }

    /// The status of each kind of message.
    fn heartbeats(&self, now: Instant) -> [HeartbeatStatus; 2] {
        [self.status.status(now), self.measurements.status(now)]
    }
}

/// The main application. A new one is made at every wake, which is how a
/// key cycle clears the latched faults.
///
/// Each unit's heartbeat, and the link to the supervisor, keeps its last
/// message, which the step reads only while the unit is present.
#[derive(Debug, Clone)]
pub struct Vcm {
    woke: Instant,
    faults: Faults,
    reporter: FaultReporter,
    status: StatusTurn,
    supervisor: Link<SupervisorToMain>,
    inverter: Heartbeat<InverterStatus>,
    front_bms: BmsLink,
    rear_bms: BmsLink,
    key: Debounce,
    accelerator: AcceleratorCheck,
    home_switch: HomeSwitchCheck,
    brake: BrakeCheck,
    vehicle: Vehicle,
    proximity: ProximityPilot,
    direction: DirectionSelector,
    torque: TorqueControl,
    stop_lamps: StopLamps,
    odometer: Odometer,
    contactors: ContactorSequence,
    /// Holds the EV relay and the VCM's own supply.
    power: PowerHold,
    /// Runs after a request to reset.
    shutdown: Shutdown,
    service: ServiceMode,
    /// As the last step returned it.
    gateway: Gateway,
    /// The current sense of high-side chip 1.
    high_side: HighSideSense,
    /// Counts the steps. Its low two bits are the counter of the torque request.
    frame_counter: u8,
    /// Runs from the last slow keep-alive.
    slow_keepalive: Option<Timeout>,
}

impl Vcm {
    /// The application as it wakes at `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            woke: now,
            faults: Faults::new(),
            reporter: FaultReporter::new(),
            status: StatusTurn::new(),
            supervisor: Link::new(now, Some(SUPERVISOR_FIRST_MESSAGE)),
            // The inverter is powered through the EV relay and is only
            // tracked from its first status.
            inverter: Self::untracked_inverter(now),
            front_bms: BmsLink::new(now),
            rear_bms: BmsLink::new(now),
            key: Debounce::new(false, Duration::ZERO, KEY_OFF_DELAY),
            accelerator: AcceleratorCheck::new(),
            home_switch: HomeSwitchCheck::new(),
            brake: BrakeCheck::new(),
            vehicle: Vehicle::new(),
            proximity: ProximityPilot::new(),
            direction: DirectionSelector::new(),
            torque: TorqueControl::new(),
            stop_lamps: StopLamps::new(),
            odometer: Odometer::new(now, None),
            contactors: ContactorSequence::new(now),
            power: PowerHold::On,
            shutdown: Shutdown::Idle,
            service: ServiceMode::Off,
            gateway: Gateway::Closed,
            high_side: HighSideSense::new(now),
            frame_counter: 0,
            slow_keepalive: None,
        }
    }

    /// This application with faults that were found before its first step.
    /// They stay latched as any other.
    #[must_use]
    pub fn with_faults(mut self, faults: Faults) -> Self {
        self.faults.latch(faults);
        self
    }

    /// This application with the stored odometer reading, before its first
    /// step. Without one the reading is not known.
    #[must_use]
    pub fn with_odometer(mut self, reading: Option<Distance>) -> Self {
        if let Some(reading) = reading {
            self.odometer.set(reading);
        }
        self
    }

    /// The heartbeat of an inverter that has not reported yet.
    const fn untracked_inverter(now: Instant) -> Heartbeat<InverterStatus> {
        Heartbeat::new(now, None, HEARTBEAT_TIMEOUT)
    }

    /// The faults latched since wake.
    pub fn faults(&self) -> Faults {
        self.faults
    }

    /// The most severe reaction among the latched faults.
    pub fn reaction(&self) -> Option<Reaction> {
        self.faults.reaction()
    }

    /// Where the contactor sequence is. The car may take current only in
    /// [`State::Closed`].
    pub fn contactor_state(&self) -> State {
        self.contactors.state()
    }

    fn receive(&mut self, now: Instant, received: &Received) {
        if let Some(supervisor) = received.supervisor {
            self.supervisor.receive(now, supervisor);
        }
        // An inverter that is switched off may send for a while. It is tracked
        // again when the relay is on.
        if let Some(status) = received.inverter_status
            && self.power.is_on()
        {
            self.inverter.receive(now, status);
        }
        self.front_bms.receive(now, &received.front_bms);
        self.rear_bms.receive(now, &received.rear_bms);
    }

    /// What the torque depends on, while the car drives and everything is known.
    fn drive(
        &self,
        now: Instant,
        inputs: &Inputs,
        conditions: &Conditions,
        direction: Direction,
        config: &Config,
    ) -> Option<Drive> {
        if self.vehicle.state(direction) != MainState::Drive {
            return None;
        }
        let position = config.pedal.position(&inputs.analog.accelerator())?;
        let inverter = self.inverter.latest(now)?;
        let packs = [conditions.front?.status, conditions.rear?.status];
        let lower = |limit: fn(&BmsStatus) -> CurrentLimit| {
            packs.iter().map(limit).min().map(Milliamperes::from)
        };
        Some(Drive {
            direction,
            pedal: if inputs.switches.is_pedal_home() {
                Fraction::ZERO
            } else {
                position
            },
            brake_applied: inputs.switches.is_brake_applied(),
            motor_rpm: inverter.rpm?,
            battery: BatteryLimits {
                voltage: inverter.dc_link,
                discharge: lower(|status| status.discharge_limit)?,
                charge: lower(|status| status.charge_limit)?,
            },
        })
    }

    /// The frames of this step. The counters advance from wake, also while the
    /// torque is zero, because the supervisor and the inverter need them.
    fn ev_can_frames(&mut self, now: Instant, torque: MillinewtonMetres) -> EvCanFrames {
        let slow_keepalive = self
            .slow_keepalive
            .is_none_or(|period| period.is_expired(now));
        if slow_keepalive {
            self.slow_keepalive = Some(Timeout::started(now, SLOW_KEEPALIVE_PERIOD));
        }
        let counter = self.frame_counter;
        self.frame_counter = counter.wrapping_add(1);
        EvCanFrames {
            torque_request: TorqueRequest {
                torque,
                counter: counter & 0x03,
            },
            keepalive_counter: counter,
            slow_keepalive,
        }
    }

    /// What this step tells the display and the manager. `outputs` has everything
    /// else that the step returns.
    fn status_message(
        &mut self,
        now: Instant,
        status: Status,
        inputs: &Inputs,
        outputs: &Outputs,
        config: &Config,
    ) -> Message {
        let analog = &inputs.analog;
        match status {
            Status::State => Message::VcmState(live::State {
                switches: inputs.switches,
                pins: outputs.pins,
                state: outputs.supervisor.state,
                direction: outputs.supervisor.direction,
                contactors: self.contactors.state().into(),
            }),
            Status::Motion => Message::VcmMotion(live::Motion {
                motor_rpm: self.inverter.latest(now).and_then(|status| status.rpm),
                speed: outputs.speed,
                torque: outputs.ev_can.torque_request.torque,
            }),
            Status::Accelerator => Message::VcmAccelerator(live::Accelerator {
                voltages: (&analog.accelerator()).into(),
                position: config.pedal.position(&analog.accelerator()),
            }),
            Status::Supervisor => {
                let supervisor = self.supervisor.latest(now);
                Message::VcmSupervisor(supervisor.map(|supervisor| live::Supervisor {
                    voltages: (&supervisor.accelerator).into(),
                    mode: supervisor.state.into(),
                    interlock: supervisor.interlock,
                    safe_power: supervisor.safe_power,
                }))
            }
            Status::Voltages => Message::VcmVoltages(live::Voltages {
                b_plus: B_PLUS_DIVIDER.at_input(analog.b_plus),
                safe_power: SAFE_POWER_DIVIDER.at_input(analog.safe_power),
                proximity: analog.pp,
            }),
            Status::Loads => Message::VcmLoads((&outputs.high_side_loads).into()),
            Status::Fault => Message::FaultStatus(self.reporter.next_message(self.faults)),
        }
    }

    /// Whether the supervisor has not sent its first message in time, or has stopped.
    fn is_supervisor_lost(&self, now: Instant) -> bool {
        matches!(
            self.supervisor.status(now),
            HeartbeatStatus::Missing | HeartbeatStatus::Lost
        )
    }

    /// The faults whose cause is present at `now`.
    fn active_faults(&self, now: Instant, inputs: &Inputs) -> Faults {
        let mut active = Faults::new();
        active.raise_if(Fault::InterlockOpen, !inputs.switches.interlock);
        active.raise_if(Fault::SupervisorLost, self.is_supervisor_lost(now));
        if let Some(fault) = self
            .supervisor
            .latest(now)
            .and_then(|supervisor| supervisor.state.fault())
        {
            active.raise(fault.into());
        }
        active.raise_if(
            Fault::InverterLost,
            self.inverter.status(now) == HeartbeatStatus::Lost,
        );
        for (bms, lost, missing) in [
            (&self.front_bms, Fault::FrontBmsLost, Fault::FrontBmsMissing),
            (&self.rear_bms, Fault::RearBmsLost, Fault::RearBmsMissing),
        ] {
            let heartbeats = bms.heartbeats(now);
            active.raise_if(lost, heartbeats.contains(&HeartbeatStatus::Lost));
            active.raise_if(missing, heartbeats.contains(&HeartbeatStatus::Missing));
        }
        active
    }
}

impl Application for Vcm {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = Config;

    /// Runs one step at `now`, every 10 ms. `config` has passed
    /// [`Config::check`].
    fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs {
        self.receive(now, &inputs.received);
        let ign = self.key.update(now, inputs.switches.ign);
        // The state is that of the last step. A refused request is forgotten.
        let allowed = self.vehicle.allows_shutdown();
        if inputs.received.reset_requested && allowed {
            self.shutdown.start();
        }
        self.service
            .step(now, &inputs.received.service, allowed, ign);
        // A supervisor that is updated is silent, and its new application begins its
        // numbers again. Safe power is off while the gateway is open.
        if self.gateway == Gateway::Open(Job::Supervisor) && self.is_supervisor_lost(now) {
            self.supervisor.wait_again(now, None);
        }
        // What the contactors and the driver's controls see.
        let key = ign && !self.shutdown.is_active() && !self.service.is_active();
        let accelerator = inputs.analog.accelerator();
        let conditions = Conditions {
            close_requested: key,
            supervisor_present: self.supervisor.latest(now).is_some(),
            safe_power: SAFE_POWER_DIVIDER.at_input(inputs.analog.safe_power) >= SAFE_POWER_OFF,
            front: self.front_bms.pack(now),
            rear: self.rear_bms.pack(now),
            link: self.inverter.latest(now).map(|status| status.dc_link),
        };
        self.faults.latch(self.active_faults(now, inputs));
        self.faults.raise_if(
            Fault::Accelerator,
            self.accelerator.update(now, &accelerator),
        );
        self.faults.latch(self.home_switch.update(
            now,
            &accelerator,
            &inputs.switches,
            &config.pedal,
        ));
        self.faults.raise_if(
            Fault::BrakeSwitches,
            self.brake.update(
                now,
                &inputs.switches,
                self.power.is_on(),
                config.brake_disagreement_time,
            ),
        );
        self.faults.latch(self.contactors.check(now, &conditions));
        let contactors = self
            .contactors
            .step(now, &conditions, self.faults.reaction());
        self.vehicle.step(&VehicleConditions {
            key,
            start: inputs.switches.crank,
            closed: contactors == State::Closed,
            reaction: self.faults.reaction(),
        });

        let brake_applied = inputs.switches.is_brake_applied();
        let motor_rpm = self.inverter.latest(now).and_then(|status| status.rpm);
        let speed = motor_rpm.map(|rpm| config.drivetrain.speed(rpm));
        if let Some(reading) = inputs.new_odometer {
            self.odometer.set(reading);
        }
        let odometer = self.odometer.step(now, speed);
        let shift = ShiftConditions {
            ready: self.vehicle.is_ready(),
            brake_applied,
            speed,
            cable: self.proximity.update(now, inputs.analog.pp),
        };
        let direction = self
            .direction
            .step(now, &inputs.switches, &shift, config.standstill_speed);
        // It is only recorded, so the state above does not depend on it.
        self.faults
            .raise_if(Fault::GearLever, self.direction.lever_fault());

        let drive = self.drive(now, inputs, &conditions, direction, config);
        let torque = self
            .torque
            .step(now, drive.as_ref(), &config.torque, &config.drivetrain);

        // After a fault the shutdown waits for no message, so that it also ends
        // when the fault is a unit that needs the update. The contactor sequence
        // opens in a limited time without one.
        let has_failed = self.faults.reaction().is_some_and(Reaction::stops_driving);
        self.power.step(
            now,
            self.service.needs_ev_relay(ign) && !self.shutdown.is_active(),
            contactors.is_open(),
            conditions.is_discharged() || self.shutdown.is_active() && has_failed,
        );
        if !self.power.is_on() {
            self.inverter = Self::untracked_inverter(now);
        }

        let braking = Braking {
            brake_applied,
            direction,
            torque,
            motor_rpm,
        };
        let stop = self
            .stop_lamps
            .step(now, &braking, &config.stop_lamps, &config.drivetrain);
        let pins = if self.power.is_on() {
            Pins {
                keep_alive: true,
                ev_ctrl: true,
                // The scale of the temperatures from the inverter is not
                // verified, so the fan follows the EV relay.
                fan_ctrl: true,
                // Off from the start of a controlled open.
                dcdc_en: contactors == State::Closed,
                stop,
                reverse: direction == Direction::Reverse,
                ..Pins::default()
            }
        } else {
            Pins {
                // The bootloader takes the supply over after the reset. The
                // supervisor has no supply of its own.
                keep_alive: self.shutdown.is_active() || self.service.job().is_some(),
                ..Pins::default()
            }
        };

        let gateway = match self.service.job() {
            Some(job)
                if contactors.is_open() && !conditions.safe_power && !self.shutdown.is_active() =>
            {
                Gateway::Open(job)
            }
            _ => Gateway::Closed,
        };
        // After the update the supervisor has as long as after a wake.
        if self.gateway == Gateway::Open(Job::Supervisor)
            && gateway == Gateway::Closed
            && self.supervisor.latest(now).is_none()
        {
            self.supervisor
                .wait_again(now, Some(SUPERVISOR_FIRST_MESSAGE));
        }
        self.gateway = gateway;

        let high_side_select =
            self.high_side
                .step(now, (&pins).into(), inputs.analog.high_side_sense);

        self.reporter.update(
            self.faults,
            self.front_bms.status.latest(now),
            self.rear_bms.status.latest(now),
        );
        // After the update, which takes the reasons of the BMS.
        let new_fault = self
            .reporter
            .next_new(self.faults)
            .map(|(fault, bms)| NewFault {
                fault,
                bms,
                since_wake: now - self.woke,
            });

        let mut outputs = Outputs {
            pins,
            high_side_select,
            high_side_loads: *self.high_side.loads(),
            contactors: contactors.command(),
            contactors_open: contactors.is_open(),
            supervisor: MainToSupervisor {
                header: self.supervisor.send(),
                state: self.vehicle.state(direction),
                direction,
                safe_power_request: contactors.needs_safe_power(),
                accelerator,
            },
            ev_can: self.ev_can_frames(now, torque),
            speed,
            odometer,
            new_fault,
            status: None,
            // The reset clears the faults, so each one is in the log first.
            reset: self.shutdown.step(self.power.is_on()) && new_fault.is_none(),
            gateway: self.gateway,
            supervisor_firmware: self.supervisor.latest(now).map(|message| message.firmware),
        };
        outputs.status = self.status.next().map(|(status, counter)| Numbered {
            message: self.status_message(now, status, inputs, &outputs, config),
            counter,
        });
        outputs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::ServiceFrames;
    use aphid_can::{AliveCounter, BmsState, Numbered, PackVoltage, StringCurrent};
    use core::ops::Deref;
    use ecu_core::Millivolts;
    use vcm_common::link::{Accelerator, Header, Sequence, SupervisorToMain};

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    /// The main application with a supervisor on the other end of the link.
    /// The supervisor answers each message it receives, as long as the inputs
    /// say that a supervisor message arrived.
    struct Bench {
        vcm: Vcm,
        link: Link<MainToSupervisor>,
        to_supervisor: Option<MainToSupervisor>,
        counter: AliveCounter,
    }

    impl Bench {
        fn new(now: Instant) -> Self {
            Self {
                vcm: Vcm::new(now),
                link: Link::new(now, None),
                to_supervisor: None,
                counter: AliveCounter::default(),
            }
        }

        fn step(&mut self, now: Instant, inputs: &Inputs) -> Outputs {
            let mut inputs = inputs.clone();
            self.counter = self.counter.next();
            set_counters(&mut inputs, self.counter);
            if let Some(from_supervisor) = &mut inputs.received.supervisor {
                if let Some(to_supervisor) = self.to_supervisor {
                    self.link.receive(now, to_supervisor);
                }
                from_supervisor.header = self.link.send();
            }
            let outputs = self.vcm.step(now, &inputs, &Config::default());
            self.to_supervisor = Some(outputs.supervisor);
            outputs
        }

        /// Steps every 10 ms from `from` up to and including `to`.
        fn run(&mut self, from: u32, to: u32, inputs: impl Fn(u32) -> Inputs) {
            for now in (from..=to).step_by(10) {
                self.step(ms(now), &inputs(now));
            }
        }
    }

    impl Deref for Bench {
        type Target = Vcm;

        fn deref(&self) -> &Vcm {
            &self.vcm
        }
    }

    /// Gives every message from the BMS controllers the alive counter.
    fn set_counters(inputs: &mut Inputs, counter: AliveCounter) {
        for bms in [
            &mut inputs.received.front_bms,
            &mut inputs.received.rear_bms,
        ] {
            if let Some(status) = &mut bms.status {
                status.counter = counter;
            }
            if let Some(measurements) = &mut bms.measurements {
                measurements.counter = counter;
            }
        }
    }

    /// Both messages from a BMS that is ready for a close. The bench sets the
    /// alive counters.
    fn reporting() -> ReceivedBms {
        ReceivedBms {
            status: Some(Numbered {
                message: BmsStatus {
                    state: BmsState::Following,
                    ..BmsStatus::default()
                },
                counter: AliveCounter::default(),
            }),
            measurements: Some(Numbered {
                message: BmsMeasurements {
                    stack: PackVoltage::from_centivolts(18_000),
                    output: PackVoltage::from_centivolts(0),
                    current: StringCurrent::from_deciamperes(0),
                },
                counter: AliveCounter::default(),
            }),
        }
    }

    /// Inputs with the interlock closed, the pedal released and every unit
    /// reporting.
    fn healthy() -> Inputs {
        let mut inputs = Inputs::default();
        inputs.switches.interlock = true;
        inputs.switches.d2 = true;
        inputs.switches.r2 = true;
        inputs.analog.accel1 = Millivolts::new(408);
        inputs.analog.accel2 = Millivolts::new(2_592);
        inputs.analog.accel_supply = Millivolts::new(2_500);
        inputs.analog.pp = Millivolts::new(3_000);
        inputs.received = Received {
            inverter_status: Some(InverterStatus::default()),
            front_bms: reporting(),
            rear_bms: reporting(),
            supervisor: Some(SupervisorToMain::default()),
            reset_requested: false,
            service: ServiceFrames::default(),
        };
        inputs
    }

    #[test]
    fn a_healthy_car_has_no_fault() {
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 2_000, |_| healthy());

        assert!(vcm.faults().is_empty());
        assert_eq!(vcm.reaction(), None);
    }

    /// D2 is low with the lever at rest, so its wire is open.
    #[test]
    fn a_broken_gear_lever_wire_is_recorded_after_100_ms() {
        let mut vcm = Bench::new(ms(0));
        let mut broken = healthy();
        broken.switches.d2 = false;
        vcm.run(0, 90, |_| broken.clone());
        assert!(vcm.faults().is_empty());

        vcm.step(ms(100), &broken);
        assert_eq!(vcm.faults(), Faults::only(Fault::GearLever));
        assert_eq!(vcm.reaction(), Some(Reaction::RecordedOnly));
    }

    #[test]
    fn an_open_interlock_opens_at_once() {
        let mut vcm = Bench::new(ms(0));
        let mut inputs = healthy();
        inputs.switches.interlock = false;
        vcm.step(ms(0), &inputs);

        assert!(vcm.faults().contains(Fault::InterlockOpen));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    #[test]
    fn a_fault_stays_latched_when_its_cause_goes() {
        let mut vcm = Bench::new(ms(0));
        let mut open = healthy();
        open.switches.interlock = false;
        vcm.step(ms(0), &open);
        vcm.run(10, 1_000, |_| healthy());

        assert_eq!(vcm.faults(), Faults::only(Fault::InterlockOpen));
    }

    /// Inputs of a healthy car whose supervisor sends nothing.
    fn without_supervisor() -> Inputs {
        let mut inputs = healthy();
        inputs.received.supervisor = None;
        inputs
    }

    #[test]
    fn a_supervisor_that_never_starts_is_lost_after_1_s() {
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 990, |_| without_supervisor());
        assert!(vcm.faults().is_empty());

        vcm.step(ms(1_000), &without_supervisor());
        assert_eq!(vcm.faults(), Faults::only(Fault::SupervisorLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    /// Its messages are new, but they echo nothing, so none of them counts.
    #[test]
    fn a_supervisor_that_never_receives_is_lost_after_1_s() {
        let mut vcm = Bench::new(ms(0));
        let deaf = |vcm: &mut Bench, now: u32| {
            vcm.to_supervisor = None;
            vcm.step(ms(now), &healthy());
        };
        for now in (0..1_000).step_by(10) {
            deaf(&mut vcm, now);
        }
        assert!(vcm.faults().is_empty());

        deaf(&mut vcm, 1_000);
        assert_eq!(vcm.faults(), Faults::only(Fault::SupervisorLost));
    }

    #[test]
    fn a_supervisor_that_stops_is_lost_100_ms_after_its_last_message() {
        // The message at 0 ms has no echo, so the one at 10 ms is the first
        // that counts.
        for last in [10, 500, 2_000] {
            let mut vcm = Bench::new(ms(0));
            vcm.run(0, last, |_| healthy());
            vcm.run(last + 10, last + 90, |_| without_supervisor());
            assert!(vcm.faults().is_empty(), "{last}");

            vcm.step(ms(last + 100), &without_supervisor());
            assert_eq!(vcm.faults(), Faults::only(Fault::SupervisorLost), "{last}");
        }
    }

    #[test]
    fn a_supervisor_that_does_not_receive_is_lost() {
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 500, |_| healthy());

        // The supervisor still sends, but echoes what it received at 500 ms.
        let frozen = |now: u32| {
            let mut inputs = healthy();
            set_counters(&mut inputs, AliveCounter::new((now / 10) as u8));
            inputs.received.supervisor = Some(SupervisorToMain {
                header: Header {
                    sequence: Sequence::new(u16::try_from(now / 10).unwrap()),
                    echo: Some(Sequence::new(50)),
                },
                ..SupervisorToMain::default()
            });
            inputs
        };
        for now in (510..=600).step_by(10) {
            vcm.vcm.step(ms(now), &frozen(now), &Config::default());
        }
        assert!(vcm.faults().is_empty());
        vcm.vcm.step(ms(610), &frozen(610), &Config::default());
        assert_eq!(vcm.faults(), Faults::only(Fault::SupervisorLost));
    }

    #[test]
    fn every_step_numbers_its_message_and_echoes_the_supervisor() {
        let mut vcm = Bench::new(ms(0));
        let mut inputs = healthy();
        inputs.received.supervisor = Some(SupervisorToMain {
            header: Header {
                sequence: Sequence::new(7),
                echo: None,
            },
            ..SupervisorToMain::default()
        });
        let first = vcm.vcm.step(ms(0), &inputs, &Config::default());
        let second = vcm.vcm.step(ms(10), &healthy(), &Config::default());

        assert_eq!(first.supervisor.header.sequence, Sequence::ZERO);
        assert_eq!(first.supervisor.header.echo, Some(Sequence::new(7)));
        assert_eq!(second.supervisor.header.sequence, Sequence::new(1));
    }

    #[test]
    fn the_message_to_the_supervisor_carries_the_accelerator() {
        let mut vcm = Bench::new(ms(0));
        let mut inputs = healthy();
        inputs.analog.accel1 = Millivolts::new(600);
        inputs.analog.accel2 = Millivolts::new(2400);
        inputs.analog.accel_supply = Millivolts::new(2500);
        let outputs = vcm.step(ms(0), &inputs);

        assert_eq!(
            outputs.supervisor.accelerator,
            Accelerator {
                signal1: Millivolts::new(600),
                signal2: Millivolts::new(2400),
                supply: Millivolts::new(2500),
            }
        );
        assert!(!outputs.supervisor.safe_power_request);
    }

    #[test]
    fn a_bms_that_never_reports_blocks_the_close() {
        let mut vcm = Bench::new(ms(0));
        let without_rear = |_| Inputs {
            received: Received {
                rear_bms: ReceivedBms::default(),
                ..healthy().received
            },
            ..healthy()
        };
        vcm.run(0, 490, without_rear);
        assert!(vcm.faults().is_empty());

        vcm.run(500, 500, without_rear);
        assert_eq!(vcm.faults(), Faults::only(Fault::RearBmsMissing));
        assert_eq!(vcm.reaction(), Some(Reaction::NoClose));
    }

    #[test]
    fn a_bms_that_stops_reporting_opens_both_packs() {
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 1_000, |_| healthy());
        let without_front = |_| Inputs {
            received: Received {
                front_bms: ReceivedBms::default(),
                ..healthy().received
            },
            ..healthy()
        };

        vcm.run(1_010, 1_090, without_front);
        assert!(vcm.faults().is_empty());
        vcm.run(1_100, 1_100, without_front);
        assert_eq!(vcm.faults(), Faults::only(Fault::FrontBmsLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    #[test]
    fn a_bms_that_stops_one_of_its_messages_is_lost() {
        let without_status = ReceivedBms {
            status: None,
            ..reporting()
        };
        let without_measurements = ReceivedBms {
            measurements: None,
            ..reporting()
        };

        for rear_bms in [without_status, without_measurements] {
            let inputs = |_| Inputs {
                received: Received {
                    rear_bms,
                    ..healthy().received
                },
                ..healthy()
            };
            let mut vcm = Bench::new(ms(0));
            vcm.run(0, 1_000, |_| healthy());
            vcm.run(1_010, 1_090, inputs);
            assert!(vcm.faults().is_empty());
            vcm.run(1_100, 1_100, inputs);
            assert_eq!(vcm.faults(), Faults::only(Fault::RearBmsLost));
            assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));

            // From wake it is missing, not lost.
            let mut vcm = Bench::new(ms(0));
            vcm.run(0, 490, inputs);
            assert!(vcm.faults().is_empty());
            vcm.run(500, 500, inputs);
            assert_eq!(vcm.faults(), Faults::only(Fault::RearBmsMissing));
        }
    }

    /// A BMS whose software hangs may still send its last message.
    #[test]
    fn a_bms_that_repeats_its_messages_is_lost() {
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 1_000, |_| healthy());
        let mut frozen = healthy();
        frozen.received.supervisor = None;
        set_counters(&mut frozen, vcm.counter);
        for now in (1_010..=1_090).step_by(10) {
            vcm.vcm.step(ms(now), &frozen, &Config::default());
        }
        assert!(vcm.faults().is_empty());
        vcm.vcm.step(ms(1_100), &frozen, &Config::default());
        assert!(vcm.faults().contains(Fault::FrontBmsLost));
        assert!(vcm.faults().contains(Fault::RearBmsLost));
    }

    #[test]
    fn the_inverter_is_only_tracked_from_its_first_status() {
        let mut vcm = Bench::new(ms(0));
        let with_key = || {
            let mut inputs = healthy();
            inputs.switches.ign = true;
            inputs
        };
        let without_inverter = |_| {
            let mut inputs = with_key();
            inputs.received.inverter_status = None;
            inputs
        };
        vcm.run(0, 200, without_inverter);
        assert!(vcm.faults().is_empty());

        vcm.run(210, 210, |_| with_key());
        vcm.run(220, 300, without_inverter);
        assert!(vcm.faults().is_empty());
        vcm.run(310, 310, without_inverter);
        assert_eq!(vcm.faults(), Faults::only(Fault::InverterLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ControlledOpen));
    }

    /// A car with `fault` latched before the first close.
    fn with_latched(fault: Fault) -> Bench {
        let mut vcm = Bench::new(ms(0));
        vcm.vcm.faults.raise(fault);
        vcm
    }

    #[test]
    fn a_brake_switch_fault_does_not_refuse_a_close() {
        // One step, in which each BMS sees the safe power that was requested.
        let step = |vcm: &mut Bench, now: u32, ign: bool| {
            let mut inputs = healthy();
            inputs.switches.ign = ign;
            let safe_power = vcm
                .to_supervisor
                .is_some_and(|sent| sent.safe_power_request);
            for bms in [
                &mut inputs.received.front_bms,
                &mut inputs.received.rear_bms,
            ] {
                if let Some(status) = &mut bms.status {
                    status.message.safe_power = safe_power;
                }
            }
            vcm.step(ms(now), &inputs);
        };
        // The time at which a close starts, within a second.
        let close = |vcm: &mut Bench, from: u32| {
            (from..from + 1_000).step_by(10).find(|&now| {
                step(vcm, now, true);
                vcm.contactor_state() == State::Enabling
            })
        };

        let mut vcm = with_latched(Fault::BrakeSwitches);
        let closing = close(&mut vcm, 0).unwrap();
        // It is still latched after an open, and the next close starts.
        for now in (closing + 10..=closing + 2_000).step_by(10) {
            step(&mut vcm, now, false);
        }
        assert_eq!(vcm.faults(), Faults::only(Fault::BrakeSwitches));
        assert_eq!(vcm.contactor_state(), State::Open);
        assert!(close(&mut vcm, closing + 2_010).is_some());

        let mut vcm = with_latched(Fault::AuxiliaryContactOpen);
        assert_eq!(close(&mut vcm, 0), None);
        assert_eq!(vcm.contactor_state(), State::Fault);
    }

    /// With the key off and an empty DC link the EV relay is off, and brake
    /// switch 2 has no feed.
    #[test]
    fn the_brake_switches_are_compared_only_with_the_ev_relay_on() {
        let braking = |ign| {
            let mut inputs = healthy();
            inputs.switches.ign = ign;
            inputs.switches.brake1 = true;
            inputs
        };
        let mut vcm = Bench::new(ms(0));
        vcm.run(0, 5_000, |_| braking(false));
        assert!(vcm.faults().is_empty());

        vcm.run(5_010, 6_010, |_| braking(true));
        assert!(!vcm.faults().contains(Fault::BrakeSwitches));
        vcm.run(6_020, 6_020, |_| braking(true));
        assert!(vcm.faults().contains(Fault::BrakeSwitches));
    }

    #[test]
    fn a_new_wake_clears_the_faults() {
        let mut vcm = Bench::new(ms(0));
        let mut open = healthy();
        open.switches.interlock = false;
        vcm.step(ms(0), &open);
        assert!(!vcm.faults().is_empty());

        let mut vcm = Bench::new(ms(60_000));
        vcm.step(ms(60_000), &healthy());
        assert!(vcm.faults().is_empty());
    }

    #[test]
    fn every_step_sends_zero_torque_with_an_advancing_counter() {
        let mut vcm = Bench::new(ms(0));
        let counters: Vec<_> = (0..6)
            .map(|step| {
                let outputs = vcm.step(ms(step * 10), &healthy());
                assert_eq!(outputs.ev_can.torque_request.torque.get(), 0);
                outputs.ev_can.torque_request.counter
            })
            .collect();

        assert_eq!(counters, [0, 1, 2, 3, 0, 1]);
    }

    #[test]
    fn the_keep_alives_go_out_every_10_and_100_ms() {
        let mut vcm = Bench::new(ms(0));
        let frames: Vec<_> = (0..300)
            .map(|step| vcm.step(ms(step * 10), &healthy()).ev_can)
            .collect();

        for (step, frames) in frames.iter().enumerate() {
            assert_eq!(usize::from(frames.keepalive_counter), step % 256);
            assert_eq!(frames.slow_keepalive, step % 10 == 0, "{step}");
        }
    }

    #[test]
    fn the_first_step_holds_the_supply_with_the_ev_and_fan_relays() {
        let mut vcm = Bench::new(ms(0));
        let mut inputs = healthy();
        inputs.switches.ign = true;
        let outputs = vcm.step(ms(0), &inputs);

        assert_eq!(
            outputs.pins,
            Pins {
                keep_alive: true,
                ev_ctrl: true,
                fan_ctrl: true,
                ..Pins::default()
            }
        );
        assert!(outputs.contactors.is_open());
    }
}
