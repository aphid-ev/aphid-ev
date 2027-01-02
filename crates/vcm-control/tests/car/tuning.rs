//! Parameters that are changed, saved and lost, in the simulated car.

use aphid_can::{FaultCode, Severity};
use ecu_core::Fraction;
use parameters::{Answer, ParameterId, Refusal, Request, Value};
use vcm_common::link::{MainState, SupervisorState};
use vcm_control::contactors::State;
use vcm_control::{Fault, Faults};

use crate::car::{CRUISE, Car};
use crate::common::memory::Memory;

const REST: ParameterId = ParameterId::new(1);
const FULL: ParameterId = ParameterId::new(2);
const FORWARD_TORQUE: ParameterId = ParameterId::new(8);

fn write_torque(car: &mut Car, millinewton_metres: i32) {
    let value = Value::I32(millinewton_metres);
    assert_eq!(
        car.ask(Request::write(FORWARD_TORQUE, value)),
        Answer::Written {
            id: FORWARD_TORQUE,
            bits: value.to_bits()
        }
    );
}

/// More torque comes no faster than when the driver presses the pedal.
#[test]
fn a_new_maximum_torque_is_followed_while_the_car_drives() {
    let mut car = Car::at_full_torque();
    write_torque(&mut car, 200_000);
    let mut before = car.torque();
    for _ in 0..200 {
        car.step();
        // One step of 10 ms with a time constant of 170 ms, of 50 Nm.
        assert!((0..=3_000).contains(&(car.torque() - before)));
        before = car.torque();
    }
    assert!((199_000..=200_000).contains(&car.torque()));

    write_torque(&mut car, 50_000);
    car.run(300);
    assert!((50_000..=51_000).contains(&car.torque()));
    assert_eq!(car.state(), MainState::Drive);
    assert_eq!(car.supervisor_state(), SupervisorState::Active);
    assert!(car.vcm.faults().is_empty());
}

/// Nothing that the passenger tries is there after the VCM has slept, unless it
/// is saved. A save is allowed while the car drives, and changes nothing.
#[test]
fn a_value_from_a_drive_is_kept_only_when_it_is_saved() {
    let mut car = Car::at_full_torque();
    write_torque(&mut car, 120_000);
    assert_eq!(car.restarted().config.torque.forward.maximum.get(), 150_000);

    assert_eq!(car.ask(Request::Save), Answer::Saved);
    car.run(1_000);
    assert_eq!(car.state(), MainState::Drive);
    let car = car.restarted();
    assert_eq!(car.config.torque.forward.maximum.get(), 120_000);
    car.close();
}

/// The procedure on the `main-firmware` wiki page. The emergency switch keeps the
/// contactors open with the key in RUN.
#[test]
fn the_pedal_is_calibrated_with_the_emergency_switch_pressed() {
    let mut car = Car::closed();
    car.rpm = Some(0);
    let requests = [
        Request::Measure(REST),
        Request::Measure(FULL),
        Request::RestoreDefaults,
    ];
    for request in requests {
        assert_eq!(
            car.ask(request),
            Answer::refuse(request, Refusal::NotInSafeState)
        );
    }

    let mut car = car.restarted();
    car.interlock = false;
    car.home_switch = Some(true);
    car.signals = Some([750, 4_250]);
    car.run(1_000);
    assert!(car.is_powered());
    assert_eq!(
        car.ask(Request::Measure(REST)),
        Answer::Measured {
            id: REST,
            bits: 1_500
        }
    );
    car.home_switch = Some(false);
    car.signals = Some([4_050, 950]);
    car.run(1_000);
    assert_eq!(
        car.ask(Request::Measure(FULL)),
        Answer::Measured {
            id: FULL,
            bits: 8_000
        }
    );
    assert_eq!(car.ask(Request::Save), Answer::Saved);

    let car = car.restarted();
    assert_eq!(car.config.pedal.rest, Fraction::from_percent(15));
    assert_eq!(car.config.pedal.full, Fraction::from_percent(80));
    car.close();
}

/// The contactors have their time to open first.
#[test]
fn the_pedal_stays_locked_until_the_contactors_have_opened() {
    let mut car = Car::closed();
    let request = Request::Measure(REST);
    car.key = false;
    while !matches!(car.vcm.contactor_state(), State::Open) {
        assert_eq!(
            car.ask(request),
            Answer::refuse(request, Refusal::NotInSafeState)
        );
        car.step();
    }
    assert!(car.packs.iter().all(|pack| pack.conducting.is_open()));
    assert!(matches!(car.ask(request), Answer::Measured { .. }));
}

/// The driver is told, and the car does not start until the values have been
/// saved and the VCM has started again.
#[test]
fn a_car_with_damaged_parameters_does_not_start() {
    let mut car = Car::with_memory(Memory::filled(0x55));
    let reports = car.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].code,
        FaultCode::Known(Fault::ParametersNotLoaded)
    );
    assert_eq!(reports[0].severity, Severity::Stop);

    assert_eq!(car.ask(Request::Save), Answer::Saved);
    let repaired = car.restarted();
    car.rpm = Some(CRUISE);
    car.start = true;
    car.brake = true;
    car.run(1_000);
    assert_eq!(car.state(), MainState::Fault);
    assert_eq!(car.vcm.faults(), Faults::only(Fault::ParametersNotLoaded));
    car.assert_stays_open();

    repaired.close();
}
