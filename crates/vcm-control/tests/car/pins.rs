//! The lamps, the relays and DCDC EN.

use can2::OpenReason;
use vcm_common::link::MainState;
use vcm_control::contactors::State;

use crate::car::{Car, Lever, REAR};

/// Changes the motor speed by `rpm` over `steps`, evenly.
fn change_speed(car: &mut Car, rpm: i16, steps: i16) {
    let from = car.rpm.unwrap();
    for step in 1..=steps {
        car.rpm = Some(from + (i32::from(rpm) * i32::from(step) / i32::from(steps)) as i16);
        car.step();
    }
}

#[test]
fn dcdc_en_is_on_only_while_the_contactors_are_closed() {
    let mut car = Car::new();
    while car.vcm.contactor_state() != State::Closed {
        assert!(!car.outputs.pins.dcdc_en, "{:?}", car.vcm.contactor_state());
        car.step();
    }
    car.step();
    assert!(car.outputs.pins.dcdc_en);

    // Off before the contactors open, both after the key and after a fault.
    car.current = 1_000;
    let mut fault = Car::closed();
    fault.current = 1_000;
    fault.packs[REAR].open_request = Some(OpenReason::CellVoltageLow);
    car.key = false;
    for mut car in [car, fault] {
        car.run_to(|state| state == State::Unloading);
        assert!(!car.outputs.pins.dcdc_en);
        assert!(!car.is_open());
    }
}

/// Moving the lever is not enough, as with the brake released.
#[test]
fn the_reverse_lamp_is_on_while_r_is_selected() {
    let mut car = Car::ready();
    car.brake = false;
    car.shift(Lever::Pushed);
    assert_eq!(car.state(), MainState::Ready);
    assert!(!car.outputs.pins.reverse);

    let mut car = Car::driving(Lever::Pushed);
    assert!(car.outputs.pins.reverse);
    car.shift(Lever::Pulled);
    assert_eq!(car.state(), MainState::Ready);
    assert!(!car.outputs.pins.reverse);

    assert!(!Car::driving(Lever::Pulled).outputs.pins.reverse);
}

#[test]
fn the_brake_turns_the_stop_lamps_on_in_every_state() {
    for mut car in [Car::new(), Car::closed(), Car::driving(Lever::Pulled)] {
        car.step();
        assert!(!car.outputs.pins.stop);
        car.brake = true;
        car.step();
        assert!(car.outputs.pins.stop);
        // Also in the fault state.
        car.interlock = false;
        car.run(100);
        assert!(car.outputs.pins.stop);
        car.brake = false;
        car.step();
        assert!(!car.outputs.pins.stop);
    }
}

/// 270 rpm are 1 m/s with the default drivetrain.
#[test]
fn lifting_off_turns_the_stop_lamps_on_when_the_car_slows_down() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(5_000);
    car.pedal = 0;
    car.run(1_000);
    assert!(car.torque() < -20_000);
    assert!(!car.outputs.pins.stop);

    change_speed(&mut car, -270, 100);
    assert!(car.outputs.pins.stop);

    // The pedal takes the regeneration away, and the car still slows down.
    car.pedal = 15;
    change_speed(&mut car, -135, 50);
    assert!(!car.outputs.pins.stop);
}
