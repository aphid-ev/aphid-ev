//! The shutdown before the main MCU resets into its bootloader.

use aphid_can::{Contactors, FaultCode};
use proptest::prelude::*;
use vcm_common::link::{MainState, SupervisorState};
use vcm_control::contactors::State;
use vcm_control::outputs::Pins;
use vcm_control::vehicle::DISCHARGE_TIMEOUT;
use vcm_control::{Fault, Faults};

use crate::car::{Car, FRONT, Lever, REAR};
use crate::drive::Event;
use crate::fault_log::{known, log};

/// The pins after the shutdown. Only the supply of the VCM is held.
const SUPPLY_ONLY: Pins = Pins {
    keep_alive: true,
    ev_ctrl: false,
    fan_ctrl: false,
    dcdc_en: false,
    stop: false,
    reverse: false,
    led_red: false,
    led_grn: false,
    inlet_lock: aphid_can::vcm::InletLock::Off,
};

/// Asks once for a reset.
fn request(car: &mut Car) {
    car.reset_requested = true;
    car.step();
    car.reset_requested = false;
}

/// Asks once, and gives the time until the reset. On the way it checks that the
/// contactors are open before the EV relay goes off, and the relay before the
/// reset.
fn reset_after(car: &mut Car) -> u32 {
    let start = car.now;
    request(car);
    let mut was_powered = true;
    loop {
        let pins = car.outputs.pins;
        assert!(pins.keep_alive);
        if !pins.ev_ctrl {
            assert_eq!(pins, SUPPLY_ONLY);
            assert!(car.is_open() && car.outputs.contactors_open);
            assert!(!car.requests_safe_power());
        }
        if car.outputs.reset {
            assert!(!was_powered);
            return car.now - start;
        }
        was_powered = pins.ev_ctrl;
        assert!(car.now - start < 20_000, "it never resets");
        car.step();
    }
}

#[test]
fn a_request_in_on_opens_the_contactors_then_the_ev_relay_and_resets() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.link_decay = 99;
    car.run(100);
    request(&mut car);
    // The torque and the DC/DC converter stop first, under load.
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert!(!car.outputs.pins.dcdc_en);
    car.run(200);
    assert!(!car.is_open());

    car.current = 0;
    car.run_to(|state| state == State::Opening);
    assert!(car.is_open() && !car.requests_safe_power());
    car.run_to(|state| state == State::Open);
    assert!(!car.supervisor_outputs.safe_power);

    // The inverter discharges the link, which it can only do with the relay on.
    assert!(car.link > 200_000);
    while car.outputs.pins.ev_ctrl {
        assert!(!car.outputs.reset);
        car.step();
    }
    assert!(car.link < 40_000);
    assert_eq!(car.outputs.pins, SUPPLY_ONLY);
    assert!(!car.outputs.reset);
    car.step();
    assert!(car.outputs.reset);

    assert!(car.vcm.faults().is_empty());
    assert_eq!(car.supervisor_state(), SupervisorState::Init);
}

/// The programming device repeats it every 100 ms or faster.
#[test]
fn a_repeated_request_does_not_take_longer() {
    let once = reset_after(&mut Car::closed());
    let mut car = Car::closed();
    let start = car.now;
    car.reset_requested = true;
    while !car.outputs.reset {
        car.step();
    }
    assert_eq!(car.now - start, once);
}

#[test]
fn a_request_in_ready_or_drive_is_refused_and_forgotten() {
    for (mut car, state) in [
        (Car::ready(), MainState::Ready),
        (Car::driving(Lever::Pulled), MainState::Drive),
        (Car::driving(Lever::Pushed), MainState::Drive),
    ] {
        car.reset_requested = true;
        car.run(1_000);
        assert_eq!(car.state(), state);
        assert_eq!(car.vcm.contactor_state(), State::Closed);
        car.reset_requested = false;

        // It has no effect in the next state that would accept one.
        car.key = false;
        car.run_to(|state| state == State::Open);
        car.key = true;
        car.run_to(|state| state == State::Closed);
        car.run(1_000);
        assert_eq!(car.state(), MainState::On);
        assert!(!car.outputs.reset);
    }
}

#[test]
fn start_and_the_gear_lever_do_nothing_after_the_request() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.run(100);
    car.brake = true;
    // START in the same step as the request is too late as well.
    car.start = true;
    car.lever = Lever::Pulled;
    request(&mut car);
    while !car.outputs.reset {
        assert_eq!(car.state(), MainState::Off);
        assert_eq!(
            car.outputs.supervisor.direction,
            aphid_can::Direction::Neutral
        );
        assert_eq!(car.torque(), 0);
        car.step();
    }
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn a_request_during_a_close_abandons_it() {
    let closed = Car::new().run_to(|state| state == State::Closed);
    for asked in (0..=closed).step_by(10) {
        let mut car = Car::new();
        car.run(asked);
        assert!(reset_after(&mut car) < 1_000, "{asked}");
        assert!(car.vcm.faults().is_empty(), "{asked}");
        assert_eq!(car.supervisor_state(), SupervisorState::Init, "{asked}");
    }
}

/// The supply is held for the bootloader, also when the VCM was about to sleep.
#[test]
fn the_key_does_not_stop_the_shutdown() {
    let mut car = Car::closed();
    request(&mut car);
    car.key = false;
    car.run(200);
    car.key = true;
    while !car.outputs.reset {
        assert!(car.outputs.pins.keep_alive);
        car.step();
    }

    let mut car = Car::closed();
    car.key = false;
    car.time_until(|car| !car.outputs.pins.keep_alive);
    assert!(reset_after(&mut car) <= 20);
}

/// Each step of the opening sequence, with the fault that it gives there.
#[test]
fn the_shutdown_ends_when_a_step_times_out() {
    type Break = fn(&mut Car);
    let steps: [(Break, Option<Fault>, u32); 6] = [
        // The current does not fall.
        (|car| car.current = 1_000, None, 1_100),
        // The link does not discharge.
        (
            |car| car.link_decay = 100,
            None,
            DISCHARGE_TIMEOUT.as_millis() + 100,
        ),
        (
            |car| car.packs[REAR].safe_power_stuck = true,
            Some(Fault::SafePowerStuck),
            100,
        ),
        (
            |car| car.safe_power_reading_stuck = true,
            Some(Fault::SafePowerStuck),
            100,
        ),
        (
            |car| {
                car.packs[FRONT].welded = Contactors {
                    negative: true,
                    ..Contactors::OPEN
                };
            },
            Some(Fault::WeldedContactor),
            100,
        ),
        (
            |car| car.packs[FRONT].silent = true,
            Some(Fault::FrontBmsLost),
            100,
        ),
    ];
    for (index, (break_it, fault, least)) in steps.into_iter().enumerate() {
        let mut car = Car::closed();
        break_it(&mut car);
        let time = reset_after(&mut car);
        assert!((least..=least + 400).contains(&time), "{index}: {time} ms");
        let faults = fault.map_or(Faults::new(), Faults::only);
        assert_eq!(car.vcm.faults(), faults, "{index}");
        assert_eq!(car.supervisor_state(), SupervisorState::Init, "{index}");
    }
}

/// Nothing answers any more, and the link stays charged.
#[test]
fn a_request_in_fault_waits_for_no_message() {
    let mut car = Car::closed();
    car.interlock = false;
    car.run(500);
    assert_eq!(car.state(), MainState::Fault);
    car.supervisor_hangs = true;
    car.inverter_silent = true;
    car.link_decay = 100;
    for pack in &mut car.packs {
        pack.silent = true;
    }
    car.run(500);
    assert_eq!(reset_after(&mut car), 20);
}

/// A fault that allows it still opens without load, for at most a second.
#[test]
fn a_request_during_a_controlled_open_after_a_fault_lets_it_finish() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.run(100);
    car.inverter_silent = true;
    car.run_to(|state| state == State::Unloading);
    assert_eq!(car.state(), MainState::Fault);
    assert!((1_000..1_200).contains(&reset_after(&mut car)));
}

/// A supervisor with another link version drops every message, and the main MCU
/// drops those of the supervisor.
#[test]
fn the_supervisor_is_not_needed() {
    let never_starts: fn(&mut Car) = |car| car.supervisor_start = u32::MAX;
    let other_version: fn(&mut Car) = |car| {
        car.serial_to_main_cut = true;
        car.serial_to_supervisor_cut = true;
    };
    for break_it in [never_starts, other_version] {
        // Before the main application gives up on it, and after.
        for (asked, state) in [
            (0, MainState::Off),
            (600, MainState::On),
            (2_000, MainState::Fault),
        ] {
            let mut car = Car::new();
            break_it(&mut car);
            car.run(asked);
            assert_eq!(car.state(), state);
            assert!(reset_after(&mut car) < 1_000, "{asked}");
        }
    }
}

/// The main MCU is silent for as long as an update takes.
#[test]
fn the_supervisor_latches_no_fault_during_the_reset() {
    let mut car = Car::closed();
    reset_after(&mut car);
    car.main_hangs = true;
    for _ in 0..1_000 {
        car.step();
        assert_eq!(car.supervisor_state(), SupervisorState::Init);
        assert!(!car.supervisor_outputs.safe_power);
    }
}

/// The numbers on the serial link are compared within half their range, which is
/// 328 s. The times are on both sides of it.
#[test]
fn the_contactors_close_again_after_the_update() {
    for awake in [1_000, 100_000, 350_000] {
        let mut car = Car::closed();
        car.run(awake);
        reset_after(&mut car);
        car.reset_main(10_000);
        car.run_to(|state| state == State::Closed);
        car.run(1_000);
        assert!(car.vcm.faults().is_empty(), "{awake}");
        assert_eq!(car.supervisor_state(), SupervisorState::Active, "{awake}");
    }
}

/// The update as the `bootloader` wiki page describes it, with the emergency stop
/// pressed before the key is turned on.
#[test]
fn the_contactors_stay_open_with_the_emergency_stop_pressed() {
    let mut car = Car::new();
    car.interlock = false;
    car.run(2_000);
    assert_eq!(car.state(), MainState::Fault);
    assert_eq!(reset_after(&mut car), 20);

    car.log.clear();
    car.reset_main(10_000);
    for _ in 0..1_000 {
        car.step();
        assert!(car.is_open() && !car.requests_safe_power());
        assert_eq!(car.supervisor_state(), SupervisorState::Init);
    }
    // Releasing it is not enough, the key has to be off as well.
    car.interlock = true;
    car.run(5_000);
    assert!(car.is_open());
}

/// The reset clears them, and the log takes one in each step.
#[test]
fn every_fault_is_in_the_log_before_the_reset() {
    let mut car = Car::closed();
    car.safe_power_reading_stuck = true;
    car.packs[FRONT].welded = Contactors {
        negative: true,
        ..Contactors::OPEN
    };
    reset_after(&mut car);
    let mut car = car.restarted();
    let mut codes: Vec<_> = known(&log(&mut car))
        .iter()
        .map(|(code, _)| *code)
        .collect();
    codes.sort_by_key(|code| format!("{code:?}"));
    assert_eq!(
        codes,
        [Fault::SafePowerStuck, Fault::WeldedContactor].map(FaultCode::Known)
    );
}

proptest! {
    /// Whatever happens before and after the request.
    #[test]
    fn the_reset_comes_only_with_everything_off(
        events in proptest::collection::vec((Event::any(), 1..60u32, any::<bool>()), 1..60),
    ) {
        let mut car = Car::closed();
        for (event, steps, request) in events {
            event.apply(&mut car);
            car.reset_requested = request;
            for _ in 0..steps {
                let was_driving = matches!(car.state(), MainState::Ready | MainState::Drive);
                let before = car.outputs;
                car.step();
                if car.outputs.reset {
                    prop_assert!(!was_driving);
                    prop_assert!(before.contactors.is_open() && before.contactors_open);
                    prop_assert_eq!(before.pins, SUPPLY_ONLY);
                    prop_assert_eq!(car.outputs.pins, SUPPLY_ONLY);
                    return Ok(());
                }
            }
        }
    }
}
