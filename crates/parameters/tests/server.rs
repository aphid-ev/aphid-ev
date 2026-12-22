//! What an ECU accepts and refuses.

mod common;

use common::*;
use parameters::{
    Action, Answer, EcuState, Info, NotLive, ParameterId, Refusal, Request, Server, Value, Values,
};

fn server() -> Server<4> {
    Server::new(Values::defaults(&TABLE), VERSION)
}

fn refused(request: Request, reason: Refusal) -> Action {
    Action::Answer(Answer::refuse(request, reason))
}

fn written(id: ParameterId, value: Value) -> Action {
    Action::Answer(Answer::Written {
        id,
        bits: value.to_bits(),
    })
}

fn unsaved_changes(server: &mut Server<4>) -> bool {
    match server.handle(Request::Info, EcuState::NotSafe) {
        Action::Answer(Answer::Info(info)) => info.unsaved_changes,
        action => panic!("{action:?}"),
    }
}

/// The fingerprint comes from a separate implementation in Python.
#[test]
fn info_has_the_version_and_the_fingerprint() {
    assert_eq!(
        server().handle(Request::Info, EcuState::NotSafe),
        Action::Answer(Answer::Info(Info {
            protocol_version: 1,
            unsaved_changes: false,
            fingerprint: FINGERPRINT,
        }))
    );
}

#[test]
fn the_firmware_version_is_answered_in_any_state() {
    for state in [EcuState::Safe, EcuState::NotSafe] {
        assert_eq!(
            server().handle(Request::FirmwareVersion, state),
            Action::Answer(Answer::FirmwareVersion(VERSION))
        );
    }
}

#[test]
fn a_write_is_in_use_and_unsaved() {
    let mut server = server();
    let value = Value::I32(-400);

    assert_eq!(
        server.handle(Request::write(TEMPERATURE, value), EcuState::NotSafe),
        written(TEMPERATURE, value)
    );
    assert_eq!(server.values().get(TEMPERATURE), Some(value));
    assert_eq!(
        server.handle(Request::Read(TEMPERATURE), EcuState::NotSafe),
        Action::Answer(Answer::Read {
            id: TEMPERATURE,
            bits: value.to_bits()
        })
    );
    assert!(unsaved_changes(&mut server));
}

#[test]
fn a_write_of_the_value_in_use_is_no_change() {
    let mut server = server();

    let _ = server.handle(Request::write(FAN, Value::Bool(true)), EcuState::Safe);

    assert!(!unsaved_changes(&mut server));
}

#[test]
fn a_write_outside_the_bounds_changes_nothing() {
    let mut server = server();

    for (id, bits) in [
        (PEDAL, 5_001),
        (TEMPERATURE, Value::I32(-401).to_bits()),
        (TEMPERATURE, 851),
        (FAN, 2),
        (ODOMETER, 1_000_000),
    ] {
        let before = server.values().get(id);
        let request = Request::Write { id, bits };

        assert_eq!(
            server.handle(request, EcuState::Safe),
            refused(request, Refusal::OutOfBounds)
        );
        assert_eq!(server.values().get(id), before);
    }
    assert!(!unsaved_changes(&mut server));
}

#[test]
fn a_parameter_that_affects_safety_is_written_only_in_the_safe_state() {
    let mut server = server();
    let request = Request::write(PEDAL, Value::U32(700));

    assert_eq!(
        server.handle(request, EcuState::NotSafe),
        refused(request, Refusal::NotInSafeState)
    );
    assert_eq!(server.values().get(PEDAL), Some(Value::U32(500)));

    assert_eq!(
        server.handle(request, EcuState::Safe),
        written(PEDAL, Value::U32(700))
    );
    assert_eq!(server.values().get(PEDAL), Some(Value::U32(700)));
}

#[test]
fn the_defaults_are_restored_only_in_the_safe_state() {
    let mut server = server();
    let _ = server.handle(Request::write(PEDAL, Value::U32(700)), EcuState::Safe);
    server.update_live(ODOMETER, Value::U32(1_234)).unwrap();

    assert_eq!(
        server.handle(Request::RestoreDefaults, EcuState::NotSafe),
        refused(Request::RestoreDefaults, Refusal::NotInSafeState)
    );
    assert_eq!(server.values().get(PEDAL), Some(Value::U32(700)));

    assert_eq!(
        server.handle(Request::RestoreDefaults, EcuState::Safe),
        Action::Answer(Answer::DefaultsRestored)
    );
    assert_eq!(server.values().get(PEDAL), Some(Value::U32(500)));
    assert_eq!(server.values().get(ODOMETER), Some(Value::U32(1_234)));
}

#[test]
fn what_the_ecu_does_not_know_is_refused() {
    let mut server = server();
    let id = ParameterId::new(3);

    for request in [Request::Read(id), Request::Write { id, bits: 0 }] {
        assert_eq!(
            server.handle(request, EcuState::Safe),
            refused(request, Refusal::UnknownParameter)
        );
    }
    let request = Request::Unknown { command: 9, id };
    assert_eq!(
        server.handle(request, EcuState::Safe),
        refused(request, Refusal::UnknownCommand)
    );
}

#[test]
fn a_save_is_allowed_at_any_time_and_clears_the_unsaved_changes() {
    let mut server = server();
    let mut memory = Memory::blank();
    let _ = server.handle(Request::write(FAN, Value::Bool(false)), EcuState::NotSafe);

    assert_eq!(
        server.handle(Request::Save, EcuState::NotSafe),
        Action::Save
    );
    assert_eq!(server.save(&STORE, &mut memory), Answer::Saved);

    assert!(!unsaved_changes(&mut server));
    let (values, _) = STORE.load(&mut memory, &TABLE);
    assert_eq!(values.get(FAN), Some(Value::Bool(false)));
}

#[test]
fn a_failed_save_is_refused_and_the_changes_stay_unsaved() {
    let mut server = server();
    let mut memory = Memory::blank();
    memory.connected = false;
    let _ = server.handle(Request::write(FAN, Value::Bool(false)), EcuState::Safe);

    assert_eq!(
        server.save(&STORE, &mut memory),
        Answer::refuse(Request::Save, Refusal::NotStored)
    );
    assert!(unsaved_changes(&mut server));
}

#[test]
fn a_live_parameter_is_written_by_the_application() {
    let mut server = server();
    let value = Value::U32(120_000);
    let request = Request::write(ODOMETER, value);

    assert_eq!(
        server.handle(request, EcuState::NotSafe),
        refused(request, Refusal::NotInSafeState)
    );
    for (stored, answer, in_use) in [
        (
            Err(MemoryError),
            Answer::refuse(request, Refusal::NotStored),
            Value::U32(0),
        ),
        (
            Ok(()),
            Answer::Written {
                id: ODOMETER,
                bits: 120_000,
            },
            value,
        ),
    ] {
        let Action::WriteLive(write) = server.handle(request, EcuState::Safe) else {
            panic!("not a live write");
        };
        assert_eq!((write.id(), write.value()), (ODOMETER, value));
        assert_eq!(server.finish_live_write(write, stored), answer);
        assert_eq!(server.values().get(ODOMETER), Some(in_use));
    }
    assert!(!unsaved_changes(&mut server));
}

#[test]
fn the_application_updates_only_live_parameters() {
    let mut server = server();

    assert_eq!(server.update_live(ODOMETER, Value::U32(1_000_000)), Ok(()));
    assert_eq!(
        server.values().get(ODOMETER),
        Some(Value::U32(1_000_000)),
        "the bounds do not limit the application"
    );
    assert_eq!(server.update_live(ODOMETER, Value::I32(1)), Err(NotLive));
    assert_eq!(server.update_live(PEDAL, Value::U32(1)), Err(NotLive));
    assert_eq!(
        server.update_live(ParameterId::new(3), Value::U32(1)),
        Err(NotLive)
    );
}
