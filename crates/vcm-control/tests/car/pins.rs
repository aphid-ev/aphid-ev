//! The lamps, the relays and DCDC EN.

use aphid_can::OpenReason;
use ecu_core::{Milliamperes, Millivolts};
use vcm_common::high_side::{Channels, Load};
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

/// 1.12 V at the sense pin is 2.2 A, and 2.5 V is the chip's fault signal.
#[test]
fn each_load_of_the_high_side_chip_is_reported() {
    let mut car = Car::driving(Lever::Pushed);
    car.high_side_sense = Channels {
        out0: Millivolts::new(1_120),
        out1: Millivolts::new(560),
        out2: Millivolts::new(280),
        out3: Millivolts::new(2_500),
    };
    // The inrush is over after 200 ms, and each output is read every 40 ms.
    car.run(300);
    let current = |milliamperes| Load::Current(Milliamperes::new(milliamperes));
    let mut loads = Channels {
        // The stop lamps are off.
        out0: Load::Unknown,
        out1: current(1_100),
        out2: current(550),
        out3: Load::Overload,
    };
    assert_eq!(car.outputs.high_side_loads, loads);

    car.brake = true;
    car.run(300);
    loads.out0 = current(2_200);
    assert_eq!(car.outputs.high_side_loads, loads);
}

/// The user of the service tool sees it. The car drives on.
#[test]
fn an_overloaded_output_has_no_reaction() {
    let mut car = Car::driving(Lever::Pushed);
    let pins = car.outputs.pins;
    car.high_side_sense.out2 = Millivolts::new(2_500);
    car.run(1_000);

    assert_eq!(car.outputs.high_side_loads.out2, Load::Overload);
    assert_eq!(car.outputs.pins, pins);
    assert_eq!(car.state(), MainState::Drive);
    assert!(car.vcm.faults().is_empty());
}
