//! The live data of the VCM, as the manager reads it from Aphid-CAN.

use std::collections::BTreeSet;

use aphid_can::vcm::{
    Accelerator, ContactorStep, Load, Loads, Motion, Pins, State, Supervisor, SupervisorMode,
    Switches, Voltages,
};
use aphid_can::{Direction, Message, OpenReason};
use ecu_core::{Fraction, MillinewtonMetres, Millivolts, Speed};
use vcm_common::link::MainState;

use crate::car::{B_PLUS, Car, Lever, REAR};

/// 50 km/h with the default gears and tyres.
const RPM: i16 = 3_756;

/// The newest message of each kind.
#[derive(Default)]
struct Live {
    state: State,
    motion: Motion,
    accelerator: Accelerator,
    supervisor: Option<Supervisor>,
    voltages: Voltages,
    loads: Loads,
}

impl Live {
    fn of(car: &mut Car) -> Self {
        let mut live = Self::default();
        let mut seen = BTreeSet::new();
        for message in car.statuses() {
            seen.insert(message.id());
            match message {
                Message::VcmState(state) => live.state = state,
                Message::VcmMotion(motion) => live.motion = motion,
                Message::VcmAccelerator(accelerator) => live.accelerator = accelerator,
                Message::VcmSupervisor(supervisor) => live.supervisor = supervisor,
                Message::VcmVoltages(voltages) => live.voltages = voltages,
                Message::VcmLoads(loads) => live.loads = loads,
                Message::FaultStatus(_) => {}
                other => panic!("{other:?}"),
            }
        }
        let all =
            (aphid_can::VCM_STATE_ID..=aphid_can::VCM_LOADS_ID).chain([aphid_can::FAULT_STATUS_ID]);
        assert_eq!(seen, all.collect());
        live
    }
}

#[test]
fn a_car_that_drives_shows_its_values() {
    let mut car = Car::driving(Lever::Pulled);
    car.pedal = 50;
    car.rpm = Some(RPM);
    car.run(2_000);
    let live = Live::of(&mut car);

    assert_eq!(live.state.state, MainState::Drive);
    assert_eq!(live.state.direction, Direction::Drive);
    assert_eq!(live.state.contactors, ContactorStep::Closed);
    let Switches {
        ign,
        brake1,
        interlock,
        ..
    } = live.state.switches;
    assert!(ign && interlock && !brake1);
    assert_eq!(live.state.pins, car.outputs.pins);
    assert!(live.state.pins.dcdc_en);

    assert_eq!(live.motion.motor_rpm, Some(RPM));
    assert_eq!(live.motion.speed, Some(Speed::from_kmh(50)));
    assert!(car.torque() > 0);
    assert_eq!(live.motion.torque.get(), car.torque() / 50 * 50);

    let position = live.accelerator.position.unwrap();
    assert!(position.abs_diff(Fraction::from_percent(50)) <= Fraction::from_percent(1));
    let voltages = live.accelerator.voltages;
    assert_eq!(voltages.supply, Millivolts::new(5_000));
    let sum = voltages.signal1 + voltages.signal2;
    assert!(sum.abs_diff(voltages.supply) <= Millivolts::new(10));

    let supervisor = live.supervisor.unwrap();
    assert_eq!(supervisor.mode, SupervisorMode::Active);
    assert!(supervisor.interlock && supervisor.safe_power);
    assert_eq!(supervisor.voltages, voltages);

    for voltage in [live.voltages.b_plus, live.voltages.safe_power] {
        assert!(voltage.abs_diff(B_PLUS) <= Millivolts::new(11));
    }
    assert!(matches!(live.loads.ev_ctrl, Load::Current(_)));
    assert_eq!(live.loads.stop, Load::Unknown);
}

#[test]
fn values_that_are_not_known_are_sent_as_unknown() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = None;
    car.supervisor_hangs = true;
    car.accelerator_open = true;
    car.run(1_000);
    let live = Live::of(&mut car);

    assert_eq!(live.motion.motor_rpm, None);
    assert_eq!(live.motion.speed, None);
    assert_eq!(live.motion.torque, MillinewtonMetres::ZERO);
    assert_eq!(live.accelerator.position, None);
    assert_eq!(live.supervisor, None);
    assert_eq!(live.state.state, MainState::Fault);
}

/// The manager also gets them after a fault, and with the key off until the VCM
/// sleeps.
#[test]
fn every_message_is_sent_in_every_state() {
    let mut car = Car::new();
    Live::of(&mut car);

    let mut car = Car::driving(Lever::Pulled);
    car.packs[REAR].open_request = Some(OpenReason::TemperatureHigh);
    car.run(3_000);
    let live = Live::of(&mut car);
    assert_eq!(live.state.state, MainState::Fault);
    assert_eq!(live.state.contactors, ContactorStep::Fault);

    car.key = false;
    car.run(20_000);
    assert!(!car.is_powered());
    let live = Live::of(&mut car);
    assert!(!live.state.switches.ign);
    assert_eq!(live.state.pins, Pins::default());
}
