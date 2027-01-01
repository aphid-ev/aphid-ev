//! The log of the faults, from a fault in the simulated car to the service tool.

use aphid_can::{Bms, BmsReason, BmsState, FaultCode, FaultRecord, OpenReason, TripReason};
use ecu_core::Speed;
use parameters::{Answer, LogWord, Refusal, Request};
use vcm_common::link::MainState;
use vcm_control::Fault;

use crate::car::{Car, FRONT, Lever, REAR};
use crate::common::memory::Memory;

/// 50 km/h with the default gears and tyres.
const RPM: i16 = 3_756;

/// Every entry, the newest first, read over the bus.
pub fn log(car: &mut Car) -> Vec<FaultRecord> {
    let Answer::LogInfo { capacity, newest } = car.ask(Request::LogInfo) else {
        panic!("no info");
    };
    let capacity = u32::from(capacity);
    let first = (newest + 1).saturating_sub(capacity).max(1);
    (first..=newest)
        .rev()
        .map(|number| {
            let mut words = [0; FaultRecord::WORDS];
            for (word, bits) in (0..).zip(&mut words) {
                let place = u8::try_from(number % capacity).unwrap();
                let word = LogWord { word, place };
                *bits = match car.ask(Request::ReadLog(word)) {
                    Answer::LogWord { bits, .. } => bits,
                    other => panic!("{other:?}"),
                };
            }
            FaultRecord::from_words(words).unwrap()
        })
        .collect()
}

pub fn known(log: &[FaultRecord]) -> Vec<(FaultCode, u32)> {
    log.iter().map(|entry| (entry.code, entry.wake)).collect()
}

#[test]
fn a_fault_is_read_after_the_next_start() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(RPM);
    car.run(10_000);
    car.packs[REAR].open_request = Some(OpenReason::TemperatureHigh);
    while car.vcm.faults().is_empty() {
        car.step();
    }
    let latched = car.outputs;
    car.run(5_000);
    assert_eq!(car.state(), MainState::Fault);

    let mut car = car.restarted();
    let log = log(&mut car);
    assert_eq!(log.len(), 1);
    let entry = log[0];
    assert_eq!(entry.code, FaultCode::Known(Fault::BmsOpenRequest));
    let reason = BmsReason::OpenRequest(OpenReason::TemperatureHigh);
    assert_eq!(entry.bms, Some((Bms::Rear, reason)));
    assert_eq!(entry.speed, Some(Speed::from_kmh(50)));
    assert_eq!(entry.odometer, latched.odometer);
    assert_eq!(entry.wake, 1);
    assert_eq!(
        Some(entry.since_wake),
        latched.new_fault.map(|new| new.since_wake)
    );
    assert!((10_000..15_000).contains(&entry.since_wake.as_millis()));
}

/// Both BMS trip in the same step as the interlock opens.
#[test]
fn several_faults_at_once_have_an_entry_each() {
    let mut car = Car::driving(Lever::Pulled);
    car.packs[FRONT].state = Some(BmsState::Tripped(TripReason::CurrentHigh));
    car.packs[REAR].state = Some(BmsState::Tripped(TripReason::CurrentHigh));
    car.interlock = false;
    car.run(5_000);

    let log = log(&mut car);
    let trips: Vec<_> = log
        .iter()
        .filter(|entry| entry.code == FaultCode::Known(Fault::BmsTrip))
        .map(|entry| entry.bms.unwrap().0)
        .collect();
    assert_eq!(trips, [Bms::Rear, Bms::Front]);
    let interlock = FaultCode::Known(Fault::InterlockOpen);
    assert!(log.iter().any(|entry| entry.code == interlock));
    // Each latched fault once, and none that has not latched.
    let faults = car.vcm.faults();
    assert_eq!(log.len(), faults.iter().count() + 1);
    assert!(log.iter().all(|entry| match entry.code {
        FaultCode::Known(fault) => faults.contains(fault),
        FaultCode::Unknown(_) => false,
    }));
}

#[test]
fn each_start_has_its_own_number() {
    let mut car = Car::driving(Lever::Pulled);
    car.interlock = false;
    car.run(1_000);
    // Two starts without a fault between them.
    let mut car = car.restarted().restarted().restarted();
    car.interlock = false;
    car.run(1_000);

    let interlock = FaultCode::Known(Fault::InterlockOpen);
    let wakes = known(&log(&mut car))
        .into_iter()
        .filter(|(code, _)| *code == interlock);
    assert!(wakes.eq([(interlock, 4), (interlock, 1)]));
}

#[test]
fn damaged_parameters_are_in_the_log() {
    let mut memory = Memory::filled(0);
    memory.bytes[..1_024].fill(0x5a);
    let mut car = Car::with_memory(memory);
    car.run(100);

    let fault = FaultCode::Known(Fault::ParametersNotLoaded);
    assert_eq!(known(&log(&mut car)), [(fault, 1)]);
}

/// The number goes on from the last entry when the count itself is damaged.
#[test]
fn a_damaged_count_of_the_starts_does_not_repeat_a_number() {
    let mut car = Car::new();
    for _ in 0..4 {
        car = car.restarted();
    }
    car.interlock = false;
    car.run(100);
    car.memory.bytes[1_056..1_088].fill(0x5a);
    let mut car = car.restarted();
    car.interlock = false;
    car.run(100);

    let wakes: Vec<_> = log(&mut car).iter().map(|entry| entry.wake).collect();
    assert_eq!(wakes, [6, 5]);
}

#[test]
fn the_log_is_cleared_only_while_the_car_stands() {
    let mut car = Car::driving(Lever::Pulled);
    car.packs[REAR].open_request = Some(OpenReason::TemperatureHigh);
    let refused = Answer::refuse(Request::ClearLog, Refusal::NotInSafeState);
    for rpm in [Some(RPM), Some(-RPM), None] {
        car.rpm = rpm;
        car.run(1_000);
        assert_eq!(car.ask(Request::ClearLog), refused);
    }
    assert!(!log(&mut car).is_empty());

    car.rpm = Some(0);
    car.run(100);
    assert_eq!(car.ask(Request::ClearLog), Answer::LogCleared);
    // A fault that is still latched does not come back.
    car.run(1_000);
    assert_eq!(log(&mut car), []);
}

/// What the car does is the same with and without the FRAM.
#[test]
fn an_fram_that_does_not_answer_changes_no_reaction() {
    let run = |connected: bool| {
        let mut car = Car::driving(Lever::Pulled);
        car.pedal = 50;
        car.rpm = Some(RPM);
        car.run(1_000);
        car.memory.connected = connected;
        car.packs[REAR].open_request = Some(OpenReason::CellVoltageLow);
        (0..300)
            .map(|_| {
                car.step();
                (car.outputs, car.supervisor_state())
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(run(true), run(false));
}
