//! The odometer in the simulated car, from the motor speed to the FRAM.

use ecu_core::{Distance, Speed};
use parameters::{Answer, ParameterId, Refusal, Request, Value};
use proptest::prelude::*;
use vcm_common::link::MainState;

use crate::car::{Car, Lever};
use crate::common::memory::Memory;

const ODOMETER: ParameterId = ParameterId::new(26);
/// 50 km/h with the default gears and tyres.
const RPM: i16 = 3_756;

fn metres(car: &Car) -> u32 {
    car.outputs.odometer.unwrap().as_metres()
}

fn write(kilometres: u32) -> Request {
    Request::write(ODOMETER, Value::U32(kilometres))
}

#[test]
fn the_distance_follows_the_motor_in_either_direction() {
    for (lever, rpm) in [(Lever::Pulled, RPM), (Lever::Pushed, -RPM)] {
        let mut car = Car::driving(lever);
        let before = metres(&car);
        car.rpm = Some(rpm);
        car.run(72_000);

        assert_eq!(car.outputs.speed, Some(Speed::from_kmh(50)));
        // 1 km at 50 km/h.
        let driven = metres(&car) - before;
        assert!((999..=1_001).contains(&driven), "{driven} m");
    }
}

/// The supply is cut while the car drives. Nothing is saved on purpose.
#[test]
fn the_reading_is_there_after_the_supply_is_lost() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(10_000);
    let before = metres(&car);
    assert!(before > 130);

    let mut car = car.restarted();
    car.step();
    assert_eq!(metres(&car), before);
}

#[test]
fn nothing_is_added_without_a_valid_motor_speed() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(5_000);
    car.rpm = None;
    car.step();
    let before = metres(&car);
    car.run(5_000);

    assert_eq!(car.outputs.speed, None);
    assert_eq!(metres(&car), before);
}

/// The last speed is not used when the inverter stops sending.
#[test]
fn nothing_is_added_after_the_inverter_is_lost() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(5_000);
    car.inverter_silent = true;
    car.run(150);
    let before = metres(&car);
    car.run(5_000);

    assert_eq!(metres(&car), before);
}

#[test]
fn the_reading_of_the_old_speedometer_is_written_while_the_car_stands() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(1_000);
    let request = write(61_234);
    assert_eq!(
        car.ask(request),
        Answer::refuse(request, Refusal::NotInSafeState)
    );

    car.rpm = Some(0);
    car.run(100);
    assert!(matches!(car.ask(request), Answer::Written { .. }));
    car.step();
    assert_eq!(metres(&car), 61_234_000);
    assert_eq!(car.state(), MainState::Drive);

    car.rpm = Some(RPM);
    car.run(72_000);
    let driven = metres(&car) - 61_234_000;
    assert!((999..=1_001).contains(&driven), "{driven} m");
    let mut car = car.restarted();
    car.step();
    assert_eq!(metres(&car), 61_234_000 + driven);
}

/// The FRAM drops out during a drive. The car drives on, and the reading is
/// stored when the FRAM answers again.
#[test]
fn an_fram_that_does_not_answer_for_a_while_loses_no_distance() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(1_000);
    car.memory.connected = false;
    car.run(5_000);
    assert_eq!(car.state(), MainState::Drive);
    assert!(car.vcm.faults().is_empty());
    car.memory.connected = true;
    car.step();

    let mut restarted = car.restarted();
    restarted.step();
    assert_eq!(metres(&restarted), metres(&car));
}

#[test]
fn a_damaged_reading_stays_unknown_until_it_is_written() {
    let mut memory = Memory::filled(0);
    memory.bytes[1_024..1_056].fill(0x5a);
    let damaged = memory.bytes.clone();
    let mut car = Car::with_memory(memory).drive(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(5_000);
    assert_eq!(car.outputs.odometer, None);
    assert_eq!(car.memory.bytes, damaged);
    let read = Request::Read(ODOMETER);
    assert_eq!(car.ask(read), Answer::refuse(read, Refusal::NotKnown));

    car.rpm = Some(0);
    car.run(100);
    assert!(matches!(car.ask(write(5_000)), Answer::Written { .. }));
    car.step();
    assert_eq!(car.outputs.odometer, Some(Distance::from_kilometres(5_000)));
    assert_eq!(
        car.ask(read),
        Answer::Read {
            id: ODOMETER,
            bits: 5_000
        }
    );
}

proptest! {
    /// Also with a write that is refused, a lost speed and a restart.
    #[test]
    fn the_reading_never_decreases_without_a_write(
        events in proptest::collection::vec(
            (proptest::option::of(-8_000..8_000i16), any::<bool>(), any::<bool>(), 1..50u32),
            1..30,
        ),
    ) {
        let mut car = Car::driving(Lever::Pulled);
        let mut before = metres(&car);
        for (rpm, restart, asks, steps) in events {
            // A standing car would accept the write.
            car.rpm = rpm.filter(|rpm| rpm.unsigned_abs() > 10);
            car.run(30);
            if asks {
                prop_assert_ne!(car.ask(write(0)), Answer::Written { id: ODOMETER, bits: 0 });
            }
            if restart {
                car = car.restarted();
            }
            for _ in 0..steps {
                car.step();
                prop_assert!(metres(&car) >= before);
                before = metres(&car);
            }
        }
    }
}
