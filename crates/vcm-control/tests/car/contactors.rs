//! The contactor sequence, step by step and with every fault.

use aphid_can::{
    BlockReason, BmsState, ContactorCommand, Contactors, OpenReason, RearContactors, TripReason,
};
use proptest::prelude::*;
use vcm_control::contactors::State;
use vcm_control::{Fault, Faults};

use crate::car::{BMS_START, Car, FRONT, PACK, Pack, REAR};

fn front(contactors: &str) -> Contactors {
    Contactors {
        negative: contactors.contains('-'),
        positive: contactors.contains('+'),
        precharge: contactors.contains('p'),
    }
}

fn command(front_contactors: &str, rear_contactors: &str) -> ContactorCommand {
    let rear = front(rear_contactors);
    ContactorCommand {
        front: front(front_contactors),
        rear: RearContactors {
            negative: rear.negative,
            positive: rear.positive,
        },
        ..ContactorCommand::default()
    }
}

#[test]
fn a_close_runs_every_step_of_the_wiki_page() {
    let mut car = Car::new();
    let closed = car.run_to(|state| state == State::Closed);
    car.run(5_000);
    assert!(car.vcm.faults().is_empty());
    assert_eq!(car.vcm.contactor_state(), State::Closed);

    // The first change is the fault clear of the wake.
    let steps: Vec<_> = car.log.iter().skip(1).map(|(_, step)| *step).collect();
    assert_eq!(
        steps,
        [
            command("", ""),
            command("-", "-"),
            command("", ""),
            command("+", "+"),
            command("", ""),
            command("-", "-+"),
            command("-p", "-+"),
            command("-+p", "-+"),
            command("-+", "-+"),
        ]
    );
    let times: Vec<_> = car
        .log
        .windows(2)
        .skip(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .collect();
    let [weld1, gap1, weld2, gap2, rear, precharge, positive] = times[..] else {
        panic!("{times:?}");
    };
    assert_eq!([weld1, weld2], [100; 2]);
    assert_eq!([gap1, gap2], [50; 2]);
    assert_eq!([rear, positive], [50; 2]);
    assert!((30..=100).contains(&precharge), "{precharge}");
    assert_eq!(closed, car.log.last().unwrap().0 + 50);
    assert!(closed < 1_000, "{closed}");

    // Each BMS measures the offset of its current before the first contactor
    // closes.
    let first = car.log[2].0;
    assert!(first >= BMS_START + 300, "{first}");
}

#[test]
fn nothing_closes_without_the_key() {
    let mut car = Car::new();
    car.key = false;
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Open);
    assert!(car.is_open());
    assert!(!car.requests_safe_power());

    car.key = true;
    car.run_to(|state| state == State::Closed);
}

#[test]
fn a_bms_that_is_not_ready_500_ms_after_wake_refuses_the_close() {
    type Break = fn(&mut Pack);
    let blocked = BmsState::Blocked(BlockReason::Started);
    let both: [(Break, Fault); 7] = [
        (
            |pack| pack.state = Some(BmsState::Tripped(TripReason::CurrentHigh)),
            Fault::BmsTrip,
        ),
        (
            |pack| pack.open_request = Some(OpenReason::CellVoltageLow),
            Fault::BmsOpenRequest,
        ),
        (|pack| pack.safe_power_stuck = true, Fault::SafePowerStuck),
        (|pack| pack.output_unknown = true, Fault::VoltageUnknown),
        (|pack| pack.stack_voltage_fault = true, Fault::StackVoltage),
        (|pack| pack.welded = front("-+"), Fault::WeldedContactor),
        (|pack| pack.welded = front("-"), Fault::WeldedContactor),
    ];
    for index in [FRONT, REAR] {
        for (n, (break_pack, fault)) in both.into_iter().enumerate() {
            let mut car = Car::new();
            break_pack(&mut car.packs[index]);
            // With one weld only the auxiliary contact tells.
            car.packs[index].contact_mismatch = n == 6;
            let time = car.run_to(|state| state == State::Fault);
            assert_eq!(time, 500, "{fault:?}");
            assert_eq!(car.vcm.faults(), Faults::only(fault));
            car.assert_stays_open();
        }

        let mut car = Car::new();
        car.packs[index].state = Some(blocked);
        let missing = [Fault::FrontBmsMissing, Fault::RearBmsMissing][index];
        car.assert_no_close(missing);
    }
}

#[test]
fn the_wake_clears_a_trip_whose_cause_has_gone() {
    let mut car = Car::new();
    car.packs[REAR].state = Some(BmsState::Tripped(TripReason::CurrentHigh));
    car.run(200);
    assert!(car.command.fault_clear && car.is_open());
    // The BMS has seen it.
    car.packs[REAR].state = None;
    car.run_to(|state| state == State::Closed);
    assert!(!car.command.fault_clear);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn safe_power_that_does_not_come_refuses_the_close() {
    let mut car = Car::new();
    car.safe_power_broken = true;
    let start = car.run_to(|state| state == State::Enabling);
    assert_eq!(car.run_to(|state| state == State::Opening), start + 100);
    car.assert_no_close(Fault::SafePowerMissing);
}

#[test]
fn the_close_waits_for_a_supervisor_that_starts_late() {
    for start in [600, 950] {
        let mut car = Car::new();
        car.supervisor_start = start;
        while car.now < start {
            car.step();
            assert!(car.is_open(), "{} ms", car.now);
            assert!(!car.requests_safe_power());
        }
        assert_eq!(car.vcm.contactor_state(), State::Open);

        let enabling = car.run_to(|state| state == State::Enabling);
        assert!((start..=start + 20).contains(&enabling), "{enabling}");
        car.run_to(|state| state == State::Closed);
        car.run(1_000);
        assert!(car.vcm.faults().is_empty());
    }
}

#[test]
fn a_supervisor_that_never_starts_refuses_the_close_after_1_s() {
    let mut car = Car::new();
    car.supervisor_start = u32::MAX;
    assert_eq!(car.run_to(|state| state == State::Fault), 1_000);
    assert!(car.log.iter().all(|(_, command)| command.is_open()));
    car.assert_no_close(Fault::SupervisorLost);
}

/// The longer time for the supervisor does not give a BMS more time.
#[test]
fn a_silent_bms_is_missing_after_500_ms_while_the_supervisor_starts() {
    let mut car = Car::new();
    car.supervisor_start = 600;
    car.packs[REAR].silent = true;
    assert_eq!(car.run_to(|state| state == State::Fault), 500);
    car.assert_no_close(Fault::RearBmsMissing);
}

/// The wake finds a contactor that has welded before it, by its auxiliary
/// contact. Here it welds after that, and only the voltages can tell.
#[test]
fn the_voltages_find_each_welded_contactor() {
    for (index, welded, step) in [
        (FRONT, "+", State::CheckingPositives),
        (FRONT, "p", State::CheckingPositives),
        (REAR, "+", State::CheckingPositives),
        (FRONT, "-", State::CheckingNegatives),
        (REAR, "-", State::CheckingNegatives),
    ] {
        let mut car = Car::new();
        car.packs[index].has_no_contacts = true;
        car.run_to(|state| state == State::Enabling);
        car.packs[index].welded = front(welded);
        let start = car.run_to(|state| state == step);
        let end = car.run_to(|state| state != step);
        assert_eq!(end, start + 100, "{welded}");
        assert_eq!(car.vcm.contactor_state(), State::Opening);
        assert!(car.is_open());
        car.assert_no_close(Fault::WeldedContactor);
    }
}

/// With the `V_out` lead broken as well, so that only the contact can tell.
#[test]
fn the_auxiliary_contacts_find_each_welded_main_contactor() {
    for (index, welded, step) in [
        (FRONT, "+", State::CheckingPositives),
        (REAR, "+", State::CheckingPositives),
        (FRONT, "-", State::CheckingNegatives),
        (REAR, "-", State::CheckingNegatives),
    ] {
        let mut car = Car::new();
        car.packs[index].output_drop = PACK;
        car.run_to(|state| state == State::Enabling);
        car.packs[index].welded = front(welded);
        car.run_to(|state| state == step);
        car.run_to(|state| state != step);
        assert_eq!(car.vcm.contactor_state(), State::Opening, "{welded}");
        car.assert_no_close(Fault::WeldedContactor);
    }
}

#[test]
fn a_pack_that_does_not_connect_stops_the_close() {
    for (index, step) in [(REAR, State::ClosingRear), (FRONT, State::OpeningPrecharge)] {
        for unknown in [false, true] {
            let mut car = Car::new();
            car.run_to(|state| state == step);
            car.packs[index].output_drop = 5_100;
            car.packs[index].output_unknown = unknown;
            car.run_to(|state| state == State::Opening);
            assert!(car.is_open());
            car.assert_no_close(if unknown {
                Fault::VoltageUnknown
            } else {
                Fault::OutputBelowStack
            });
        }
    }
}

#[test]
fn a_short_circuit_fails_the_precharge_three_times() {
    let mut car = Car::new();
    car.short = true;
    let mut starts = Vec::new();
    for _ in 0..3 {
        let start = car.run_to(|state| matches!(state, State::Precharging { .. }));
        assert_eq!(car.run_to(|state| state == State::Opening), start + 100);
        assert!(car.is_open());
        starts.push(start);
    }
    assert_eq!(car.vcm.faults(), Faults::only(Fault::PrechargeFailed));
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] >= 30_000, "{starts:?}");
    }
    car.assert_no_close(Fault::PrechargeFailed);
}

/// The front pack sees no current when the circuit outside is open, and only
/// the inverter knows that the link is empty.
#[test]
fn the_precharge_needs_the_inverter() {
    for silent in [false, true] {
        let mut car = Car::new();
        car.inverter_silent = silent;
        car.link_error = -15_100;
        let start = car.run_to(|state| matches!(state, State::Precharging { .. }));
        assert_eq!(car.run_to(|state| state == State::Opening), start + 500);
        assert!(car.vcm.faults().is_empty());
    }
}

#[test]
fn a_precharge_that_works_the_second_time_closes() {
    let mut car = Car::new();
    car.short = true;
    car.run_to(|state| matches!(state, State::Precharging { .. }));
    car.run_to(|state| state == State::Open);
    car.short = false;
    car.run_to(|state| state == State::Closed);
    assert!(car.now > 30_000);
    assert!(car.vcm.faults().is_empty());
}

/// Turning the key must not skip the time in which the resistor cools.
#[test]
fn the_key_does_not_shorten_the_rest_of_the_resistor() {
    let mut car = Car::new();
    car.short = true;
    let first = car.run_to(|state| matches!(state, State::Precharging { .. }));
    car.run(1_000);
    car.key = false;
    car.run(1_000);
    car.key = true;
    let second = car.run_to(|state| matches!(state, State::Precharging { .. }));
    assert!(second - first >= 30_000);
}

#[test]
fn a_key_off_opens_when_the_current_is_below_5_a() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.run(100);
    car.key = false;
    let start = car.run_to(|state| state == State::Unloading);
    car.run(200);
    assert_eq!(car.command, command("-+", "-+"));
    assert!(car.requests_safe_power());
    car.current = -49;
    car.step();
    assert!(car.is_open());
    assert!(!car.requests_safe_power());
    assert!(car.now - start < 300);

    assert_eq!(car.vcm.contactor_state(), State::Opening);
    car.run_to(|state| state == State::Open);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn a_controlled_open_waits_at_most_a_second() {
    let mut car = Car::closed();
    car.current = 50;
    car.run(100);
    car.key = false;
    let start = car.run_to(|state| state == State::Unloading);
    assert_eq!(car.run_to(|state| state == State::Opening), start + 1_000);
    assert!(car.is_open());
}

#[test]
fn a_short_dropout_of_the_key_does_not_open() {
    let mut car = Car::closed();
    car.key = false;
    car.run(90);
    car.key = true;
    car.run(1_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
}

/// Until the inverter has discharged the link, the voltage at the terminals
/// looks like a weld.
#[test]
fn a_new_close_waits_until_the_link_is_discharged() {
    let mut car = Car::closed();
    car.link_decay = 99;
    car.key = false;
    car.run_to(|state| state == State::Open);
    assert!(car.link > 200_000);
    car.key = true;
    car.run(500);
    assert_eq!(car.vcm.contactor_state(), State::Open);
    car.run_to(|state| state == State::Closed);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn a_key_off_during_a_close_opens_at_once() {
    for step in 0..60 {
        let mut car = Car::new();
        car.run_to(|state| state == State::Enabling);
        car.run(step * 10);
        car.key = false;
        car.run(110);
        assert!(car.is_open() || car.vcm.contactor_state() == State::Unloading);
        car.run(1_000);
        assert_eq!(car.vcm.contactor_state(), State::Open, "{step}");
        assert!(car.vcm.faults().is_empty(), "{:?}", car.vcm.faults());
    }
}

/// Safe power comes on after the VCM has already released it.
#[test]
fn a_key_off_just_after_the_request_is_no_fault() {
    let mut car = Car::new();
    let enabling = car.run_to(|state| state == State::Enabling);
    for steps in 5..15 {
        let mut car = Car::new();
        car.run(enabling - steps * 10);
        car.key = false;
        car.run(2_000);
        assert_eq!(car.vcm.contactor_state(), State::Open, "{steps}");
        assert!(car.vcm.faults().is_empty(), "{:?}", car.vcm.faults());
    }
}

#[test]
fn safe_power_that_stays_after_the_release_is_a_fault() {
    let mut car = Car::closed();
    car.key = false;
    car.run_to(|state| state == State::Unloading);
    car.packs[REAR].safe_power_stuck = true;
    let start = car.run_to(|state| state == State::Opening);
    assert_eq!(car.run_to(|state| state == State::Fault), start + 100);
    car.assert_no_close(Fault::SafePowerStuck);
}

#[test]
fn a_contactor_that_welds_while_closed_is_found_after_the_open() {
    let mut car = Car::closed();
    car.packs[FRONT].welded = front("-");
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::WeldedContactor);
}

#[test]
fn a_fault_that_cannot_wait_opens_in_the_same_step() {
    type Break = fn(&mut Car);
    let faults: [(Break, Fault); 4] = [
        (
            |car| car.packs[REAR].state = Some(BmsState::Blocked(BlockReason::Started)),
            Fault::BmsBlocked,
        ),
        (
            |car| car.packs[FRONT].state = Some(BmsState::Tripped(TripReason::CurrentHigh)),
            Fault::BmsTrip,
        ),
        (
            |car| car.packs[FRONT].state = Some(BmsState::Blocked(BlockReason::SafePowerLost)),
            Fault::SafePowerLost,
        ),
        (|car| car.interlock = false, Fault::InterlockOpen),
    ];
    for (break_car, fault) in faults {
        let mut car = Car::closed();
        car.current = 2_000;
        car.run(100);
        break_car(&mut car);
        car.step();
        assert!(car.is_open(), "{fault:?}");
        assert!(!car.requests_safe_power());
        assert!(car.vcm.faults().contains(fault), "{:?}", car.vcm.faults());
        car.run(200);
        car.assert_stays_open();
    }
}

#[test]
fn a_lost_bms_opens_both_packs() {
    for index in [FRONT, REAR] {
        let mut car = Car::closed();
        car.current = 2_000;
        car.packs[index].silent = true;
        car.run(90);
        assert!(!car.is_open());
        car.step();
        assert!(car.is_open());
        let lost = [Fault::FrontBmsLost, Fault::RearBmsLost][index];
        assert_eq!(car.vcm.faults(), Faults::only(lost));
        car.run(200);
        car.assert_stays_open();
    }
}

#[test]
fn an_open_request_reduces_the_current_first() {
    let mut car = Car::closed();
    car.current = 2_000;
    car.run(100);
    car.packs[REAR].open_request = Some(OpenReason::CellVoltageLow);
    car.step();
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert_eq!(car.command, command("-+", "-+"));
    car.run(300);
    car.current = 0;
    car.step();
    assert!(car.is_open());
    // The BMS trips 1.5 s after its request.
    car.assert_no_close(Fault::BmsOpenRequest);
}

/// The supervisor finds the same fault in the same step, and asks for the same.
#[test]
fn a_faulty_accelerator_reduces_the_current_first() {
    let mut car = Car::closed();
    car.current = 500;
    car.accelerator_open = true;
    car.run(100);
    assert!(car.vcm.faults().is_empty());
    car.step();
    let faults = Faults::only(Fault::Accelerator).with(Fault::SupervisorAcceleratorSignal);
    assert_eq!(car.vcm.faults(), faults);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert!(!car.is_open());

    car.run(500);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    car.current = 0;
    car.run_to(|state| state == State::Fault);
    // It stays latched when the wire makes contact again.
    car.accelerator_open = false;
    car.assert_stays_open();
    assert_eq!(car.vcm.faults(), faults);
}

#[test]
fn an_immediate_open_does_not_wait_for_a_controlled_one() {
    let mut car = Car::closed();
    car.current = 2_000;
    car.key = false;
    car.run_to(|state| state == State::Unloading);
    car.interlock = false;
    car.step();
    assert!(car.is_open());
}

#[test]
fn a_wrong_output_voltage_opens_after_100_ms() {
    for index in [FRONT, REAR] {
        for unknown in [false, true] {
            let break_pack = |car: &mut Car, broken: bool| {
                car.packs[index].output_unknown = broken && unknown;
                car.packs[index].output_drop = if broken { 5_100 } else { 5_000 };
            };
            let mut car = Car::closed();
            break_pack(&mut car, true);
            car.run(100);
            break_pack(&mut car, false);
            car.run(1_000);
            assert_eq!(car.vcm.contactor_state(), State::Closed);

            break_pack(&mut car, true);
            car.run(110);
            assert_eq!(car.vcm.contactor_state(), State::Unloading);
            car.assert_no_close(if unknown {
                Fault::VoltageUnknown
            } else {
                Fault::OutputBelowStack
            });
        }
    }
}

#[test]
fn a_fault_that_is_only_recorded_refuses_the_next_close() {
    // V_link more than 20 V too high for 1 s. Its frame has steps of 0.5 V.
    let mut car = Car::closed();
    car.link_error = 20_000;
    car.run(5_000);
    assert!(car.vcm.faults().is_empty());
    car.link_error = 20_500;
    car.run(1_000);
    assert!(car.vcm.faults().is_empty());
    car.step();
    assert_eq!(
        car.vcm.faults(),
        Faults::only(Fault::MeasurementDisagreement)
    );
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::MeasurementDisagreement);
}

#[test]
fn a_broken_auxiliary_lead_is_recorded_after_the_close() {
    let mut car = Car::new();
    let closing = car.run_to(|state| state == State::ClosingFront);
    car.packs[FRONT].contact_lead_broken = true;
    let closed = car.run_to(|state| state == State::Closed);
    car.run(90);
    assert!(car.vcm.faults().is_empty());
    car.step();
    assert_eq!(car.vcm.faults(), Faults::only(Fault::AuxiliaryContactOpen));
    assert!(closed - closing >= 100);
    car.run(5_000);
    assert_eq!(car.vcm.contactor_state(), State::Closed);
    car.key = false;
    car.run_to(|state| state == State::Fault);
    car.assert_no_close(Fault::AuxiliaryContactOpen);
}

/// Something that goes wrong or changes during a run.
#[derive(Debug, Clone, Copy)]
enum Event {
    Key(bool),
    Interlock(bool),
    Short(bool),
    Silent(usize, bool),
    Blocked(usize, bool),
    OpenRequest(usize, bool),
    OutputUnknown(usize, bool),
    SafePowerBroken(bool),
    InverterSilent(bool),
    /// One contactor welds at the start.
    Welded(usize, u8),
}

impl Event {
    fn any() -> impl Strategy<Value = Self> {
        let pack = 0..2usize;
        prop_oneof![
            any::<bool>().prop_map(Self::Key),
            any::<bool>().prop_map(Self::Interlock),
            any::<bool>().prop_map(Self::Short),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::Silent(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::Blocked(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::OpenRequest(pack, on)),
            (pack.clone(), any::<bool>()).prop_map(|(pack, on)| Self::OutputUnknown(pack, on)),
            any::<bool>().prop_map(Self::SafePowerBroken),
            any::<bool>().prop_map(Self::InverterSilent),
            (pack, 0..3u8).prop_map(|(pack, contactor)| Self::Welded(pack, contactor)),
        ]
    }

    fn apply(self, car: &mut Car) {
        match self {
            Self::Key(on) => car.key = on,
            Self::Interlock(closed) => car.interlock = closed,
            Self::Short(on) => car.short = on,
            Self::Silent(pack, on) => car.packs[pack].silent = on,
            Self::Blocked(pack, on) => {
                car.packs[pack].state = on.then_some(BmsState::Blocked(BlockReason::CommandLost));
            }
            Self::OpenRequest(pack, on) => {
                car.packs[pack].open_request = on.then_some(OpenReason::CurrentHigh);
            }
            Self::OutputUnknown(pack, on) => car.packs[pack].output_unknown = on,
            Self::SafePowerBroken(on) => car.safe_power_broken = on,
            Self::InverterSilent(on) => car.inverter_silent = on,
            // A weld in the middle of a sequence is a second fault.
            Self::Welded(pack, contactor) if car.now == 0 => {
                car.packs[pack].welded = front(["-", "+", "p"][usize::from(contactor)]);
            }
            Self::Welded(..) => {}
        }
    }
}

proptest! {
    /// Whatever happens and when, `Car::flow` finds no inrush current, and an
    /// open that has begun ends with every contactor open.
    #[test]
    fn the_packs_never_connect_without_precharge(
        first in Event::any(),
        events in proptest::collection::vec((0..120u32, Event::any()), 0..12),
    ) {
        let mut car = Car::new();
        first.apply(&mut car);
        for (steps, event) in events {
            // A short of the closed bus is for the fuse, not the sequence. So
            // is one in the step where the front pack connects.
            car.run(steps * 10);
            if !matches!(event, Event::Short(true)) || !car.is_front_connected() {
                event.apply(&mut car);
            }
        }
        car.key = false;
        car.run(1_500);
        prop_assert!(car.is_open());
        prop_assert!(!car.requests_safe_power());
    }
}
