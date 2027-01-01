//! The service mode: the inverter and the supervisor are reached from the service
//! socket, with the contactors open.

use aphid_can::Contactors;
use boot_protocol::{Command, Frame, NodeId, SubBlock};
use parameters::{Answer, LogWord, ParameterId, Refusal, Request, Value};
use proptest::prelude::*;
use vcm_common::link::{MainState, SupervisorState};
use vcm_control::contactors::State;
use vcm_control::service::{Gateway, Job, SERVICE_TIMEOUT};
use vcm_control::{Fault, Faults};

use crate::car::{Car, FRONT, Lever, SUPERVISOR_VERSION, SupervisorBoot};
use crate::common::memory::VERSION;
use crate::drive::Event;

const SUPERVISOR: NodeId = NodeId::VCM_SUPERVISOR;

/// A diagnostic request to the inverter.
fn diagnostics() -> Vec<Frame> {
    vec![Frame::new(0x784, &[0; 8]).unwrap()]
}

/// What the manager repeats until the bootloader of the supervisor answers.
fn catch_supervisor() -> Vec<Frame> {
    vec![Frame::reset_request(SUPERVISOR), Frame::catch(SUPERVISOR)]
}

/// The frames that start each job.
fn jobs() -> [(Job, Vec<Frame>); 2] {
    [
        (Job::Inverter, diagnostics()),
        (Job::Supervisor, catch_supervisor()),
    ]
}

/// One step, with what always holds for the gateway.
fn step(car: &mut Car) {
    let gateway = car.outputs.gateway;
    if gateway != Gateway::Closed {
        assert!(car.is_open() && car.outputs.contactors_open);
        assert!(!car.requests_safe_power());
    }
    car.step();
    if gateway == Gateway::Closed {
        assert_eq!((car.to_ev_can.len(), car.to_aphid_can.len()), (0, 0));
    }
}

fn run(car: &mut Car, millis: u32) {
    for _ in 0..millis / 10 {
        step(car);
    }
}

/// Steps until the tool gets an answer on Aphid-CAN, and gives the time.
fn time_to_answer(car: &mut Car) -> u32 {
    let start = car.now;
    loop {
        step(car);
        if !car.to_aphid_can.is_empty() {
            return car.now - start;
        }
        assert!(car.now - start < 20_000, "no answer");
    }
}

/// Catches the bootloader of the supervisor, and waits until the gateway is open for
/// one that was caught before.
fn catch(car: &mut Car) {
    car.tool = catch_supervisor();
    while car.supervisor_boot != Some(SupervisorBoot::Caught)
        || car.outputs.gateway != Gateway::Open(Job::Supervisor)
    {
        step(car);
    }
}

/// Updates the supervisor as the manager does, with `millis` of block data.
fn update_supervisor(car: &mut Car, millis: u32) {
    catch(car);
    car.tool = vec![Frame::block_data(
        SUPERVISOR,
        &SubBlock::new(0, &[0; 7]).unwrap(),
    )];
    let was_powered = car.outputs.pins.ev_ctrl;
    for _ in 0..millis / 10 {
        step(car);
        assert_eq!(car.to_ev_can.len(), 1);
        assert!(was_powered || !car.outputs.pins.ev_ctrl);
    }
    car.tool = vec![Frame::command(SUPERVISOR, &Command::Start)];
    time_to_answer(car);
    car.tool.clear();
    assert_eq!(car.supervisor_boot, None);
}

#[test]
fn a_job_opens_the_contactors_before_anything_is_forwarded() {
    for (job, frames) in jobs() {
        let mut car = Car::closed();
        car.current = 1_000;
        car.tool = frames;
        step(&mut car);
        // The controlled sequence, which waits for the current to fall.
        assert_eq!(car.vcm.contactor_state(), State::Unloading);
        run(&mut car, 200);
        assert!(!car.is_open());
        assert_eq!(car.outputs.gateway, Gateway::Closed);
        car.current = 0;
        time_to_answer(&mut car);
        assert_eq!(car.outputs.gateway, Gateway::Open(job));
        assert_eq!(car.vcm.contactor_state(), State::Open);
        assert!(car.vcm.faults().is_empty());
    }
}

#[test]
fn the_inverter_answers_with_the_ev_relay_on() {
    let mut car = Car::closed();
    car.tool = diagnostics();
    time_to_answer(&mut car);
    for _ in 0..6_000 {
        step(&mut car);
        assert_eq!(car.to_ev_can, diagnostics());
        assert_eq!(car.to_aphid_can.len(), 1);
        assert!(car.outputs.pins.ev_ctrl && !car.outputs.pins.dcdc_en);
        assert_eq!(car.torque(), 0);
    }
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn the_supervisor_is_updated_with_the_ev_relay_off() {
    let mut car = Car::closed();
    car.tool = catch_supervisor();
    // The inverter discharges the DC link first, which needs the relay.
    while car.outputs.pins.ev_ctrl {
        step(&mut car);
    }
    assert!(car.link < 40_000);
    update_supervisor(&mut car, 30_000);
    assert!(!car.outputs.pins.ev_ctrl && car.outputs.pins.keep_alive);
    run(&mut car, 10_000);
    // The new application is accepted, and the silence was no fault.
    assert!(car.vcm.faults().is_empty());
    assert_eq!(car.supervisor_state(), SupervisorState::Init);
    assert!(car.is_open());

    car.key = false;
    run(&mut car, 200);
    car.key = true;
    car.run_to(|state| state == State::Closed);
    car.run(1_000);
    assert!(car.vcm.faults().is_empty());
    assert_eq!(car.supervisor_state(), SupervisorState::Active);
}

/// The supervisor has another link version, or an update that stopped halfway has
/// left it in its bootloader. The main MCU starts the job before it gives up on
/// the supervisor, and after.
#[test]
fn an_update_needs_nothing_from_the_serial_link() {
    let other_version: fn(&mut Car) = |car| {
        car.serial_to_main_cut = true;
        car.serial_to_supervisor_cut = true;
    };
    let stopped_halfway: fn(&mut Car) = |car| car.supervisor_boot = Some(SupervisorBoot::Caught);
    for break_it in [other_version, stopped_halfway] {
        for asked in [0, 600, 3_000] {
            let mut car = Car::new();
            break_it(&mut car);
            run(&mut car, asked);
            let lost = if asked > 1_000 {
                Faults::only(Fault::SupervisorLost)
            } else {
                Faults::new()
            };
            assert_eq!(car.vcm.faults(), lost);
            update_supervisor(&mut car, 10_000);
            // The silence of the update adds nothing.
            assert_eq!(car.vcm.faults(), lost, "{asked}");
        }
    }
}

#[test]
fn a_supervisor_that_does_not_come_back_is_a_fault() {
    let mut car = Car::closed();
    catch(&mut car);
    car.tool.clear();
    run(&mut car, SERVICE_TIMEOUT.as_millis());
    assert!(car.vcm.faults().is_empty());
    run(&mut car, 1_100);
    assert_eq!(car.vcm.faults(), Faults::only(Fault::SupervisorLost));
    assert!(car.is_open());

    // Running the update again resumes it.
    car.tool = vec![Frame::command(SUPERVISOR, &Command::Erase)];
    time_to_answer(&mut car);
    update_supervisor(&mut car, 1_000);
}

/// It is lost while it may still have safe power on.
#[test]
fn a_supervisor_that_stops_while_the_contactors_open_is_a_fault() {
    let mut car = Car::closed();
    car.current = 1_000;
    car.tool = catch_supervisor();
    step(&mut car);
    car.supervisor_hangs = true;
    run(&mut car, 2_000);
    assert!(car.vcm.faults().contains(Fault::SupervisorLost));
    assert!(car.is_open());
}

/// A supervisor that ignores the request, or that keeps the main MCU off EV-CAN. The
/// tool sends before the key is turned on, and so catches the bootloader.
#[test]
fn a_supervisor_that_does_not_reset_is_caught_after_a_wake() {
    let mut car = Car::closed();
    car.supervisor_ignores_reset = true;
    car.tool = catch_supervisor();
    run(&mut car, 10_000);
    assert_eq!(car.supervisor_boot, None);
    // The VCM sleeps when the tool has stopped and the key is off.
    car.tool.clear();
    car.key = false;
    let start = car.now;
    while car.outputs.pins.keep_alive {
        step(&mut car);
    }
    assert!(car.now - start <= SERVICE_TIMEOUT.as_millis() + 20);

    let mut car = car.restarted();
    car.reset_supervisor();
    car.supervisor_ignores_reset = true;
    car.tool = catch_supervisor();
    assert!(time_to_answer(&mut car) < 100);
    assert_eq!(car.supervisor_boot, Some(SupervisorBoot::Caught));
}

#[test]
fn a_job_in_ready_or_drive_is_refused_and_forgotten() {
    for (_, frames) in jobs() {
        for (mut car, state) in [
            (Car::ready(), MainState::Ready),
            (Car::driving(Lever::Pulled), MainState::Drive),
            (Car::driving(Lever::Pushed), MainState::Drive),
        ] {
            car.tool.clone_from(&frames);
            for _ in 0..1_000 {
                step(&mut car);
                assert_eq!(car.state(), state);
                assert_eq!(car.vcm.contactor_state(), State::Closed);
                assert_eq!(car.outputs.gateway, Gateway::Closed);
            }
            car.tool.clear();
            car.key = false;
            car.run_to(|state| state == State::Open);
            car.key = true;
            car.run_to(|state| state == State::Closed);
            run(&mut car, 1_000);
            assert_eq!(car.vcm.contactor_state(), State::Closed);
        }
    }
}

#[test]
fn start_and_the_gear_lever_do_nothing_in_the_service_mode() {
    for (_, frames) in jobs() {
        let mut car = Car::closed();
        car.tool = frames;
        car.brake = true;
        car.start = true;
        car.lever = Lever::Pulled;
        car.pedal = 50;
        for _ in 0..500 {
            step(&mut car);
            assert_eq!(car.state(), MainState::Off);
            assert_eq!(
                car.outputs.supervisor.direction,
                aphid_can::Direction::Neutral
            );
            assert_eq!(car.torque(), 0);
        }
        assert!(car.is_open());
    }
}

#[test]
fn the_contactors_stay_open_after_the_job_until_the_key_has_been_off() {
    for (_, frames) in jobs() {
        let mut car = Car::closed();
        car.tool = frames;
        time_to_answer(&mut car);
        car.tool.clear();
        run(&mut car, SERVICE_TIMEOUT.as_millis() + 20);
        assert_eq!(car.outputs.gateway, Gateway::Closed);
        for _ in 0..6_000 {
            step(&mut car);
            assert!(car.is_open() && !car.requests_safe_power());
        }
        car.key = false;
        run(&mut car, 200);
        car.key = true;
        car.run_to(|state| state == State::Closed);
    }
}

#[test]
fn the_other_job_starts_after_the_first_has_ended() {
    for [(first, first_frames), (second, second_frames)] in [jobs(), {
        let [inverter, supervisor] = jobs();
        [supervisor, inverter]
    }] {
        let mut car = Car::closed();
        car.tool = first_frames;
        time_to_answer(&mut car);
        car.tool = second_frames;
        for _ in 0..SERVICE_TIMEOUT.as_millis() / 10 - 1 {
            step(&mut car);
            assert_eq!(car.outputs.gateway, Gateway::Open(first));
            assert!(car.to_ev_can.is_empty());
        }
        time_to_answer(&mut car);
        assert_eq!(car.outputs.gateway, Gateway::Open(second));
    }
}

#[test]
fn the_supply_is_held_with_the_key_off() {
    for (job, frames) in jobs() {
        let mut car = Car::closed();
        car.tool = frames;
        time_to_answer(&mut car);
        car.key = false;
        for _ in 0..3_000 {
            step(&mut car);
            assert!(car.outputs.pins.keep_alive);
            assert_eq!(car.outputs.gateway, Gateway::Open(job));
        }
        car.tool.clear();
        // Then the VCM sleeps.
        run(&mut car, 16_000);
        assert!(!car.outputs.pins.keep_alive);
    }
}

/// Safe power that is on is a fault and closes the gateway, also during an update.
#[test]
fn safe_power_that_reads_as_on_stops_the_gateway() {
    for (_, frames) in jobs() {
        let mut car = Car::closed();
        car.tool = frames;
        time_to_answer(&mut car);
        car.safe_power_reading_stuck = true;
        car.step();
        assert_eq!(car.outputs.gateway, Gateway::Closed);
        assert_eq!(car.vcm.faults(), Faults::only(Fault::SafePowerStuck));
    }
}

/// Other faults do not.
#[test]
fn a_fault_does_not_stop_the_service_mode() {
    let breaks: [fn(&mut Car); 3] = [
        |car| car.interlock = false,
        |car| car.packs[FRONT].silent = true,
        |car| {
            car.packs[FRONT].welded = Contactors {
                negative: true,
                ..Contactors::OPEN
            };
        },
    ];
    for (job, frames) in jobs() {
        for (index, break_it) in breaks.into_iter().enumerate() {
            let mut car = Car::closed();
            break_it(&mut car);
            run(&mut car, 2_000);
            car.tool.clone_from(&frames);
            time_to_answer(&mut car);
            run(&mut car, 1_000);
            assert_eq!(car.outputs.gateway, Gateway::Open(job), "{index}");
        }
    }
}

/// The reset of the main MCU takes over, and its bootloader does not forward.
#[test]
fn a_reset_of_the_main_mcu_ends_the_service_mode() {
    for (_, frames) in jobs() {
        let mut car = Car::closed();
        car.tool = frames;
        time_to_answer(&mut car);
        car.reset_requested = true;
        while !car.outputs.reset {
            step(&mut car);
            assert_eq!(car.outputs.gateway, Gateway::Closed);
        }
    }
}

/// The version of the supervisor as the service tool gets it.
fn supervisor_version(car: &mut Car) -> Option<Answer> {
    car.ask_node(SUPERVISOR, Request::FirmwareVersion)
}

#[test]
fn the_vcm_answers_for_the_version_of_its_supervisor() {
    let mut car = Car::closed();
    let version = Some(Answer::FirmwareVersion(SUPERVISOR_VERSION));
    assert_eq!(supervisor_version(&mut car), version);
    assert_eq!(
        car.ask(Request::FirmwareVersion),
        Answer::FirmwareVersion(VERSION)
    );

    // Not during its update, and again with the new application.
    catch(&mut car);
    run(&mut car, 200);
    assert_eq!(supervisor_version(&mut car), None);
    update_supervisor(&mut car, 1_000);
    run(&mut car, 200);
    assert_eq!(supervisor_version(&mut car), version);
}

#[test]
fn a_supervisor_that_is_not_there_has_no_answer() {
    let other_version: fn(&mut Car) = |car| car.serial_to_main_cut = true;
    let never_starts: fn(&mut Car) = |car| car.supervisor_start = u32::MAX;
    for break_it in [other_version, never_starts] {
        let mut car = Car::new();
        break_it(&mut car);
        run(&mut car, 2_000);
        assert_eq!(supervisor_version(&mut car), None);
        assert_eq!(car.ask_node(SUPERVISOR, Request::Info), None);
    }
}

#[test]
fn the_supervisor_knows_no_other_command() {
    let id = ParameterId::new(1);
    let word = LogWord { word: 0, place: 0 };
    let mut car = Car::closed();
    let config = car.config.clone();
    for request in [
        Request::Info,
        Request::Read(id),
        Request::write(id, Value::U32(1_000)),
        Request::Save,
        Request::RestoreDefaults,
        Request::Measure(id),
        Request::LogInfo,
        Request::ReadLog(word),
        Request::ClearLog,
        Request::Unknown { command: 200, id },
    ] {
        let refusal = Answer::refuse(request, Refusal::UnknownCommand);
        assert_eq!(car.ask_node(SUPERVISOR, request), Some(refusal));
    }
    assert_eq!(car.config, config);
}

#[test]
fn the_vcm_answers_for_no_other_node() {
    let mut car = Car::closed();
    for node in (0..=15).filter_map(NodeId::new) {
        let answers = car.ask_node(node, Request::FirmwareVersion).is_some();
        assert_eq!(answers, [NodeId::VCM, SUPERVISOR].contains(&node));
    }
}

proptest! {
    /// Whatever the driver, the car and the tool do. The torque request is always
    /// among what the tool sends.
    #[test]
    fn only_the_listed_frames_pass_and_only_with_the_contactors_open(
        events in proptest::collection::vec(
            (
                Event::any(),
                1..60u32,
                proptest::option::of(0..2usize),
                proptest::collection::vec(0..=0x7ffu16, 8),
            ),
            1..40,
        ),
    ) {
        let mut car = Car::closed();
        for (event, steps, job, ids) in events {
            event.apply(&mut car);
            car.tool = ids
                .into_iter()
                .chain([0x1d4])
                .filter_map(|id| Frame::new(id, &[0; 8]))
                .collect();
            if let Some(job) = job {
                car.tool.extend(jobs()[job].1.iter());
            }
            for _ in 0..steps {
                let was_driving = matches!(car.state(), MainState::Ready | MainState::Drive);
                step(&mut car);
                prop_assert!(!was_driving || car.to_ev_can.is_empty());
                for frame in &car.to_ev_can {
                    let listed = [0x784, 0x7b4, 0x7d4, 0x7e4, 0x7f4];
                    prop_assert!(listed.contains(&frame.id()));
                }
            }
        }
    }
}
