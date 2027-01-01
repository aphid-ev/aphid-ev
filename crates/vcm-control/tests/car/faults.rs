//! The table under "Fault reactions" on the `safety` wiki page, for the rows
//! that need more than one application. Those where the main application only
//! looks at what a BMS or the inverter reports are in `contactors`, and those of
//! the pedal's home switch in `drive`.

use aphid_can::{
    BlockReason, Bms, BmsReason, BmsState, Contactors, Direction, FaultCode, FaultReport,
    OpenReason, Severity, TripReason,
};
use ecu_core::MillinewtonMetres;
use vcm_common::link::{
    MainState, STOP_TIMEOUT, STOP_TORQUE_TIMEOUT, SupervisorFault, SupervisorState,
};
use vcm_control::contactors::State;
use vcm_control::{Fault, Faults, Outputs};

use crate::car::{Car, FRONT, Lever, REAR};

type Break = fn(&mut Car);
type Bug = fn(&mut Outputs);

/// A car at full torque with 200 A from the battery.
fn under_load() -> Car {
    let mut car = Car::at_full_torque();
    car.current = 2_000;
    car.run(100);
    car
}

/// Whether both BMS controllers hold every output open.
fn packs_are_open(car: &Car) -> bool {
    car.packs.iter().all(|pack| pack.outputs.is_open())
}

/// The driver brakes at full pedal, and the main MCU does not read the brake
/// switches.
fn miss_the_brake(car: &mut Car) {
    car.main_misses_brake = true;
    car.brake = true;
}

#[test]
fn an_open_interlock_loop_opens_everything_at_once() {
    let mut car = under_load();
    car.interlock = false;
    car.step();
    assert_eq!(
        car.supervisor_state(),
        SupervisorState::Fault(SupervisorFault::InterlockOpen)
    );
    assert!(!car.supervisor_outputs.safe_power);
    assert!(!car.supervisor_outputs.main_ev_can_standby);
    assert!(car.is_open());
    assert_eq!(car.torque(), 0);
    // Each MCU reads the loop at an input of its own.
    assert_eq!(
        car.vcm.faults(),
        Faults::only(Fault::InterlockOpen).with(Fault::SupervisorInterlockOpen)
    );
    car.step();
    assert!(packs_are_open(&car));
    car.interlock = true;
    car.assert_stays_open();
}

#[test]
fn a_main_application_that_stops_loses_safe_power_after_100_ms() {
    let mut car = under_load();
    car.main_hangs = true;
    let time = car.time_until(|car| !car.supervisor_outputs.safe_power);
    assert!((90..=110).contains(&time), "{time}");
    assert_eq!(
        car.supervisor_state(),
        SupervisorState::Fault(SupervisorFault::MainLost)
    );
    assert!(car.supervisor_outputs.main_ev_can_standby);
    car.step();
    assert!(packs_are_open(&car));
}

/// The main application still runs, but the supervisor does not hear it.
#[test]
fn a_main_application_that_the_supervisor_does_not_hear_loses_safe_power_after_100_ms() {
    let mut car = under_load();
    car.serial_to_supervisor_cut = true;
    let time = car.time_until(|car| !car.supervisor_outputs.safe_power);
    assert!((90..=110).contains(&time), "{time}");
    assert!(car.supervisor_outputs.main_ev_can_standby);
    car.step();
    assert!(packs_are_open(&car));
    assert!(car.is_open());
    car.run(200);
    car.assert_stays_open();
}

/// Its pins stay as they are, so safe power stays on.
#[test]
fn a_supervisor_that_stops_is_an_immediate_open_after_100_ms() {
    let breaks: [Break; 2] = [
        |car| car.supervisor_hangs = true,
        |car| car.serial_to_main_cut = true,
    ];
    for break_supervisor in breaks {
        let mut car = under_load();
        break_supervisor(&mut car);
        let time = car.time_until(Car::is_open);
        assert!((90..=110).contains(&time), "{time}");
        assert_eq!(car.vcm.faults(), Faults::only(Fault::SupervisorLost));
        assert_eq!(car.torque(), 0);
        car.step();
        assert!(packs_are_open(&car));
    }
}

#[test]
fn an_inverter_that_is_lost_is_a_controlled_open_after_100_ms() {
    let mut car = under_load();
    car.inverter_silent = true;
    let time = car.time_until(|car| !car.vcm.faults().is_empty());
    assert_eq!(time, 100);
    assert_eq!(car.vcm.faults(), Faults::only(Fault::InverterLost));
    assert_eq!(car.torque(), 0);
    car.run(500);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    car.current = 0;
    car.step();
    assert!(car.is_open());
    car.assert_no_close(Fault::InverterLost);
}

/// The main application sends the same request again and again.
#[test]
fn torque_requests_that_do_not_advance_lose_safe_power_after_100_ms() {
    let mut car = under_load();
    car.bug = Some(|outputs| outputs.ev_can.torque_request.counter = 0);
    let time = car.time_until(|car| !car.supervisor_outputs.safe_power);
    assert!((90..=120).contains(&time), "{time}");
    assert_eq!(
        car.supervisor_state(),
        SupervisorState::Fault(SupervisorFault::TorqueRequestLost)
    );
    assert!(car.supervisor_outputs.main_ev_can_standby);
    car.step();
    assert!(packs_are_open(&car));
    assert!(car.is_open());
    car.run(200);
    car.assert_stays_open();
}

/// A fault that only the supervisor finds, and the time until it does.
struct SupervisorOnly {
    fault: SupervisorFault,
    time: u32,
    cause: Break,
}

const SUPERVISOR_ONLY: [SupervisorOnly; 3] = [
    SupervisorOnly {
        fault: SupervisorFault::TorqueRequest,
        time: 200,
        cause: miss_the_brake,
    },
    SupervisorOnly {
        fault: SupervisorFault::AcceleratorSignal,
        time: 100,
        cause: |car| car.supervisor_accelerator_open = true,
    },
    SupervisorOnly {
        fault: SupervisorFault::DirectionChange,
        time: 10,
        cause: |car| car.bug = Some(|outputs| outputs.supervisor.direction = Direction::Reverse),
    },
];

/// The torque goes first, and safe power stays on until the main application
/// has opened the contactors without load.
#[test]
fn a_supervisor_that_asks_for_a_stop_gets_a_controlled_open() {
    for SupervisorOnly { fault, time, cause } in SUPERVISOR_ONLY {
        let mut car = under_load();
        cause(&mut car);
        let found = car.time_until(|car| car.supervisor_state() != SupervisorState::Active);
        assert_eq!(car.supervisor_state(), SupervisorState::Stopping(fault));
        assert!((time..=time + 20).contains(&found), "{fault:?}: {found}");
        assert_eq!(car.torque(), 0);
        assert_eq!(car.state(), MainState::Fault);
        assert_eq!(car.vcm.faults(), Faults::only(fault.into()));

        car.run(500);
        assert_eq!(car.vcm.contactor_state(), State::Unloading);
        assert_eq!(car.supervisor_state(), SupervisorState::Stopping(fault));
        assert!(!packs_are_open(&car));
        car.current = 0;
        car.step();
        assert!(car.is_open());
        assert!(car.supervisor_outputs.safe_power);
        car.step();
        assert_eq!(car.supervisor_state(), SupervisorState::Fault(fault));
        assert!(!car.supervisor_outputs.main_ev_can_standby);
        assert!(packs_are_open(&car));
        car.assert_no_close(fault.into());
    }
}

/// The main application is done well before the supervisor cuts safe power, also
/// when the current stays.
#[test]
fn a_stop_is_done_before_the_supervisor_cuts_safe_power() {
    let mut car = under_load();
    miss_the_brake(&mut car);
    car.time_until(|car| car.supervisor_state() != SupervisorState::Active);
    let time = car.time_until(|car| !car.requests_safe_power());
    assert!((1_000..STOP_TIMEOUT.as_millis() - 300).contains(&time));
    car.step();
    assert_eq!(
        car.supervisor_state(),
        SupervisorState::Fault(SupervisorFault::TorqueRequest)
    );
}

/// A close carries no load, so it is abandoned at once.
#[test]
fn a_supervisor_that_asks_for_a_stop_during_a_close_abandons_it() {
    let mut car = Car::new();
    car.run_to(|state| state == State::CheckingNegatives);
    car.supervisor_accelerator_open = true;
    car.time_until(|car| car.supervisor_state() != SupervisorState::Active);
    assert!(car.is_open());
    assert!(!car.requests_safe_power());
    assert_eq!(car.vcm.contactor_state(), State::Opening);
    car.run(200);
    car.assert_no_close(Fault::SupervisorAcceleratorSignal);
}

/// The torque stays, or the contactors do.
#[test]
fn a_main_application_that_ignores_a_stop_loses_safe_power() {
    let above_the_ceiling = |outputs: &mut Outputs| {
        outputs.ev_can.torque_request.torque = MillinewtonMetres::from_newton_metres(250);
    };
    let holds_on = |outputs: &mut Outputs| {
        outputs.supervisor.safe_power_request = true;
        outputs.contactors.front.negative = true;
        outputs.contactors.front.positive = true;
        outputs.contactors.rear.negative = true;
        outputs.contactors.rear.positive = true;
    };
    let bugs: [(Bug, u32); 2] = [
        (above_the_ceiling, STOP_TORQUE_TIMEOUT.as_millis()),
        (holds_on, STOP_TIMEOUT.as_millis()),
    ];
    for (bug, allowed) in bugs {
        let mut car = under_load();
        car.bug = Some(bug);
        miss_the_brake(&mut car);
        car.time_until(|car| car.supervisor_state() != SupervisorState::Active);
        assert!(car.supervisor_outputs.safe_power);
        let time = car.time_until(|car| !car.supervisor_outputs.safe_power);
        assert_eq!(time, allowed);
        assert_eq!(
            car.supervisor_state(),
            SupervisorState::Fault(SupervisorFault::StopIgnored)
        );
        assert!(car.supervisor_outputs.main_ev_can_standby);
        car.step();
        assert!(packs_are_open(&car));
    }
}

#[test]
fn a_contactor_command_that_is_lost_opens_both_packs_after_100_ms() {
    let mut car = under_load();
    car.command_lost = true;
    let time = car.time_until(packs_are_open);
    assert!((90..=110).contains(&time), "{time}");
    for pack in &car.packs {
        assert_eq!(pack.state(), BmsState::Blocked(BlockReason::CommandLost));
    }
    assert!(car.is_open());
    assert_eq!(car.vcm.faults(), Faults::only(Fault::BmsBlocked));
    car.command_lost = false;
    car.run(200);
    car.assert_stays_open();
}

/// The BMS follows commands again, but there is none to close.
#[test]
fn a_bms_that_resets_opens_both_packs() {
    for index in [FRONT, REAR] {
        for step in [State::ClosingRear, State::OpeningPrecharge, State::Closed] {
            let mut car = Car::new();
            car.run_to(|state| state == step);
            let now = car.now;
            car.packs[index].reset(now);
            car.step();
            assert!(car.is_open(), "{step:?}");
            assert_eq!(car.vcm.faults(), Faults::only(Fault::BmsBlocked));
            car.step();
            assert!(packs_are_open(&car));
            car.run(200);
            assert_eq!(car.packs[index].state(), BmsState::Following);
            car.assert_stays_open();
        }
    }
}

/// `Car::flow` finds the inrush current if the BMS follows the command.
#[test]
fn a_front_pack_commanded_closed_without_precharge_stays_open() {
    let mut car = Car::new();
    car.run_to(|state| state == State::ClosingRear);
    car.bug = Some(|outputs| {
        outputs.contactors.front = Contactors {
            negative: true,
            positive: true,
            precharge: false,
        };
    });
    car.step();
    car.bug = None;
    car.step();
    assert_eq!(
        car.packs[FRONT].state(),
        BmsState::Blocked(BlockReason::NotPrecharged)
    );
    assert!(car.is_open());
    assert_eq!(car.vcm.faults(), Faults::only(Fault::BmsBlocked));
    car.step();
    assert!(packs_are_open(&car));
    car.run(200);
    car.assert_stays_open();
}

#[test]
fn safe_power_that_is_lost_while_closed_opens_everything_at_once() {
    let mut car = under_load();
    car.safe_power_broken = true;
    car.step();
    for pack in &car.packs {
        assert_eq!(pack.state(), BmsState::Blocked(BlockReason::SafePowerLost));
    }
    assert!(packs_are_open(&car));
    assert!(car.is_open());
    assert_eq!(car.vcm.faults(), Faults::only(Fault::SafePowerLost));
    // Both follow commands again, and there is none to close.
    car.safe_power_broken = false;
    car.run(200);
    car.assert_stays_open();
}

/// 360 A, above the 350 A of the trip.
#[test]
fn a_short_circuit_trips_both_bms_after_100_ms() {
    let mut car = under_load();
    car.current = 3_600;
    let time = car.time_until(packs_are_open);
    assert!((100..=120).contains(&time), "{time}");
    assert_eq!(
        car.packs[REAR].state(),
        BmsState::Tripped(TripReason::CurrentHigh)
    );
    assert!(car.is_open());
    assert_eq!(car.vcm.faults(), Faults::only(Fault::BmsTrip));
    car.run(200);
    car.assert_stays_open();
}

/// The brake switches after 1 s and the gear lever after 100 ms.
#[test]
fn a_faulty_brake_switch_or_gear_lever_refuses_nothing() {
    let causes: [(Break, Fault, u32); 2] = [
        (
            |car| {
                car.brake = true;
                car.brake_switch_broken = [false, true];
            },
            Fault::BrakeSwitches,
            1_000,
        ),
        (|car| car.lever_wire_open = true, Fault::GearLever, 100),
    ];
    for (cause, fault, time) in causes {
        let mut car = Car::driving(Lever::Pulled);
        cause(&mut car);
        let found = car.time_until(|car| !car.vcm.faults().is_empty());
        assert!((time..=time + 10).contains(&found), "{fault:?}: {found}");
        car.run(1_000);
        assert_eq!(car.vcm.faults(), Faults::only(fault));
        assert_eq!(car.vcm.contactor_state(), State::Closed);
        assert_eq!(car.supervisor_state(), SupervisorState::Active);

        car.key = false;
        car.run_to(|state| state == State::Open);
        car.key = true;
        car.run_to(|state| state == State::Closed);
        assert_eq!(car.vcm.faults(), Faults::only(fault));
    }
}

/// A report as it is sent when it is the only one.
fn only_report(fault: Fault, severity: Severity) -> FaultReport {
    FaultReport {
        code: FaultCode::Known(fault),
        severity,
        bms: None,
        position: 1,
        count: 1,
    }
}

#[test]
fn a_car_without_a_fault_reports_none() {
    let mut car = Car::driving(Lever::Pulled);
    assert_eq!(car.reports(), []);
}

/// The driver learns about it before the car is switched off.
#[test]
fn a_fault_of_the_main_application_is_reported_while_the_car_drives() {
    let mut car = Car::driving(Lever::Pulled);
    car.pedal = 0;
    car.home_switch = Some(false);
    car.run(1_500);
    assert_eq!(car.state(), MainState::Drive);
    assert_eq!(
        car.reports(),
        [only_report(Fault::PedalHomeOpen, Severity::NoRestart)]
    );
}

#[test]
fn the_fault_that_the_supervisor_asks_for_a_stop_for_is_reported() {
    for SupervisorOnly { fault, cause, .. } in SUPERVISOR_ONLY {
        let mut car = under_load();
        cause(&mut car);
        car.time_until(|car| car.supervisor_state() != SupervisorState::Active);
        car.current = 0;
        car.run(100);
        assert_eq!(car.reports(), [only_report(fault.into(), Severity::Stop)]);
    }
}

/// The BMS controllers see that safe power is gone in the same step as the main
/// application hears from the supervisor why.
#[test]
fn the_fault_that_the_supervisor_cuts_safe_power_for_is_reported() {
    let mut car = under_load();
    car.bug = Some(|outputs| outputs.ev_can.torque_request.counter = 0);
    car.time_until(|car| !car.supervisor_outputs.safe_power);
    assert!(car.is_open());
    assert!(
        car.vcm
            .faults()
            .contains(Fault::SupervisorTorqueRequestLost)
    );
    // The supervisor has also taken the main MCU off EV-CAN, so the inverter is
    // lost a moment later.
    car.run(200);
    let codes: Vec<_> = car.reports().iter().map(|report| report.code).collect();
    assert!(codes.contains(&FaultCode::Known(Fault::SupervisorTorqueRequestLost)));
}

/// The supervisor takes none of the messages from the new start, because their
/// numbers begin again, and the main application hears no echo.
#[test]
fn a_main_application_that_resets_while_driving_reports_a_lost_supervisor() {
    let mut car = under_load();
    car.reset_main(300);
    car.log.clear();
    car.run(1_010);
    assert_eq!(car.vcm.contactor_state(), State::Fault);
    assert_eq!(
        car.reports(),
        [only_report(Fault::SupervisorLost, Severity::Stop)]
    );
    car.assert_stays_open();
}

/// It goes on where it was, so the supervisor hears it again and can say what
/// happened.
#[test]
fn a_main_application_that_pauses_while_driving_opens_when_it_goes_on() {
    let mut car = under_load();
    car.main_hangs = true;
    car.run(300);
    assert!(packs_are_open(&car));
    car.main_hangs = false;
    car.step();
    assert!(car.is_open());
    assert_eq!(car.torque(), 0);
    car.run(100);
    assert!(car.vcm.faults().contains(Fault::SupervisorMainLost));
    car.assert_stays_open();
}

#[test]
fn a_trip_is_reported_for_each_bms_with_its_reason() {
    let mut car = under_load();
    car.current = 3_600;
    car.time_until(packs_are_open);
    car.current = 0;
    let reason = BmsReason::Trip(TripReason::CurrentHigh);
    let report = |bms, position| FaultReport {
        bms: Some((bms, reason)),
        position,
        count: 2,
        ..only_report(Fault::BmsTrip, Severity::Stop)
    };
    assert_eq!(car.reports(), [report(Bms::Front, 1), report(Bms::Rear, 2)]);
}

#[test]
fn an_open_request_and_a_block_are_reported_with_the_bms_and_its_reason() {
    let mut car = under_load();
    car.packs[REAR].open_request = Some(OpenReason::TemperatureHigh);
    car.step();
    car.current = 0;
    car.run(100);
    let request = BmsReason::OpenRequest(OpenReason::TemperatureHigh);
    assert_eq!(
        car.reports(),
        [FaultReport {
            bms: Some((Bms::Rear, request)),
            ..only_report(Fault::BmsOpenRequest, Severity::Stop)
        }]
    );

    let mut car = under_load();
    let now = car.now;
    car.packs[FRONT].reset(now);
    car.run(100);
    let block = BmsReason::Block(BlockReason::Started);
    assert_eq!(
        car.reports(),
        [FaultReport {
            bms: Some((Bms::Front, block)),
            ..only_report(Fault::BmsBlocked, Severity::Stop)
        }]
    );
}
