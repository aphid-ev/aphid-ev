//! The parameters from the FRAM and from the service tool.

mod common;

use common::memory::{Memory, VERSION};
use ecu_core::{Distance, Fraction, Millivolts, Speed};
use parameters::{Answer, ParameterId, Persistence, Refusal, Request, Value};
use vcm_control::settings::TABLE;
use vcm_control::{Config, Fault, Faults, Inputs, Outputs, Settings};

const REST: ParameterId = ParameterId::new(1);
const FULL: ParameterId = ParameterId::new(2);
const FORWARD_TORQUE: ParameterId = ParameterId::new(8);
const FORWARD_START: ParameterId = ParameterId::new(9);
const FORWARD_END: ParameterId = ParameterId::new(10);
const TRAVEL_START: ParameterId = ParameterId::new(14);
const ODOMETER: ParameterId = ParameterId::new(26);

/// What a step returns while the car stands with open contactors.
fn open() -> Outputs {
    Outputs {
        contactors_open: true,
        ..closed()
    }
}

/// The same with closed contactors.
fn closed() -> Outputs {
    Outputs {
        speed: Some(Speed::ZERO),
        odometer: Some(Distance::ZERO),
        ..Outputs::default()
    }
}

/// The home switch closed, and ACCEL 1 at `millivolts` at a sensor with 5 V.
fn pedal_at(millivolts: u32) -> Inputs {
    let pins = vcm_common::link::Accelerator {
        signal1: Millivolts::new(millivolts),
        signal2: Millivolts::new(5_000 - millivolts),
        supply: Millivolts::new(5_000),
    }
    .at_pins();
    let mut inputs = Inputs::default();
    inputs.analog.accel1 = pins.signal1;
    inputs.analog.accel2 = pins.signal2;
    inputs.analog.accel_supply = pins.supply;
    inputs.switches.pedal_home = false;
    inputs
}

fn ask(settings: &mut Settings, memory: &mut Memory, request: Request) -> Answer {
    settings.answer(request, &mut pedal_at(680), &open(), memory)
}

/// Settings with a torque that is not the default, saved in `memory`.
fn save_torque(memory: &mut Memory, millinewton_metres: i32) -> Answer {
    let mut settings = Settings::load(memory, VERSION);
    let request = Request::write(FORWARD_TORQUE, Value::I32(millinewton_metres));
    assert!(matches!(
        ask(&mut settings, memory, request),
        Answer::Written { .. }
    ));
    ask(&mut settings, memory, Request::Save)
}

fn torque(settings: &Settings) -> i32 {
    settings.config().torque.forward.maximum.get()
}

#[test]
fn a_new_board_runs_on_the_defaults_without_a_fault() {
    for byte in [0x00, 0xff] {
        let settings = Settings::load(&mut Memory::filled(byte), VERSION);

        assert_eq!(*settings.config(), Config::default());
        assert_eq!(settings.faults(), Faults::new());
    }
}

#[test]
fn a_saved_value_is_there_after_a_restart() {
    let mut memory = Memory::filled(0);
    assert_eq!(save_torque(&mut memory, 120_000), Answer::Saved);

    let settings = Settings::load(&mut memory, VERSION);

    assert_eq!(torque(&settings), 120_000);
    assert_eq!(settings.faults(), Faults::new());
}

#[test]
fn a_value_that_is_not_saved_is_gone_after_a_restart() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let request = Request::write(FORWARD_TORQUE, Value::I32(120_000));
    ask(&mut settings, &mut memory, request);
    assert_eq!(torque(&settings), 120_000);

    assert_eq!(torque(&Settings::load(&mut memory, VERSION)), 150_000);
}

#[test]
fn a_power_loss_during_a_save_leaves_the_old_or_the_new_values() {
    let mut before = Memory::filled(0);
    save_torque(&mut before, 100_000);
    save_torque(&mut before, 110_000);
    let saved = TABLE
        .parameters()
        .iter()
        .filter(|parameter| parameter.persistence == Persistence::Saved);
    let copy = 6 + 6 * saved.count() + 4;
    for written in 0..=copy {
        let mut memory = before.clone();
        let mut settings = Settings::load(&mut memory, VERSION);
        let request = Request::write(FORWARD_TORQUE, Value::I32(120_000));
        ask(&mut settings, &mut memory, request);
        memory.power = Some(written);
        assert_eq!(
            ask(&mut settings, &mut memory, Request::Save),
            Answer::refuse(Request::Save, Refusal::NotStored)
        );
        memory.power = None;

        let settings = Settings::load(&mut memory, VERSION);
        let expected = if written == copy { 120_000 } else { 110_000 };
        assert_eq!(torque(&settings), expected, "after {written} bytes");
        assert_eq!(settings.faults(), Faults::new());
    }
}

/// The defaults are in use, and the VCM is told.
fn assert_not_loaded(memory: &mut Memory) {
    let settings = Settings::load(memory, VERSION);
    assert_eq!(settings.faults(), Faults::only(Fault::ParametersNotLoaded));
    assert_eq!(*settings.config(), Config::default());
}

#[test]
fn parameters_that_cannot_be_read_are_a_fault() {
    let mut memory = Memory::filled(0);
    save_torque(&mut memory, 120_000);
    memory.bytes[20] ^= 1;
    assert_not_loaded(&mut memory);

    let mut memory = Memory::filled(0);
    save_torque(&mut memory, 120_000);
    memory.connected = false;
    assert_not_loaded(&mut memory);
}

/// As after an update to a firmware with other bounds or other rules. The
/// copies are made with the format on the `parameters` wiki page.
#[test]
fn a_saved_value_that_is_not_accepted_is_a_fault() {
    let mut memory = Memory::filled(0);
    memory.save(&[(8, 200_001)]);
    assert_not_loaded(&mut memory);

    // The speed limit forward starts above its end.
    memory.save(&[(8, 120_000), (9, 950), (10, 900)]);
    assert_not_loaded(&mut memory);

    memory.save(&[(8, 120_000), (9, 900), (10, 950)]);
    let settings = Settings::load(&mut memory, VERSION);
    assert_eq!(settings.faults(), Faults::new());
    assert_eq!(torque(&settings), 120_000);
}

/// A save makes the FRAM good again, and the fault stays until the restart.
#[test]
fn a_save_repairs_a_damaged_memory_for_the_next_start() {
    let mut memory = Memory::filled(0x55);
    let mut settings = Settings::load(&mut memory, VERSION);
    assert_eq!(
        ask(&mut settings, &mut memory, Request::Save),
        Answer::Saved
    );
    assert_eq!(settings.faults(), Faults::only(Fault::ParametersNotLoaded));

    assert_eq!(Settings::load(&mut memory, VERSION).faults(), Faults::new());
}

#[test]
fn a_write_that_does_not_fit_with_another_parameter_is_refused() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    // The start is 90 km/h and the end 100 km/h.
    let start = Request::write(FORWARD_START, Value::U32(1_050));
    let end = Request::write(FORWARD_END, Value::U32(1_150));

    assert_eq!(
        ask(&mut settings, &mut memory, start),
        Answer::refuse(start, Refusal::Conflict)
    );
    assert_eq!(*settings.config(), Config::default());
    for request in [end, start] {
        assert!(matches!(
            ask(&mut settings, &mut memory, request),
            Answer::Written { .. }
        ));
    }
    let forward = settings.config().torque.forward;
    assert_eq!(forward.limit_start, Speed::from_kmh(105));
    assert_eq!(forward.limit_end, Speed::from_kmh(115));
}

#[test]
fn only_the_pedal_and_the_defaults_need_open_contactors() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let mut inputs = pedal_at(700);
    for parameter in TABLE.parameters() {
        let request = Request::write(parameter.id, parameter.range.default());
        let answer = settings.answer(request, &mut inputs, &closed(), &mut memory);
        let expected = match parameter.id {
            REST | FULL => Answer::refuse(request, Refusal::OnlyMeasured),
            id => Answer::Written {
                id,
                bits: parameter.range.default().to_bits(),
            },
        };
        assert_eq!(answer, expected, "{}", parameter.name);
    }
    for request in [
        Request::Measure(REST),
        Request::Measure(FULL),
        Request::RestoreDefaults,
    ] {
        assert_eq!(
            settings.answer(request, &mut inputs, &closed(), &mut memory),
            Answer::refuse(request, Refusal::NotInSafeState)
        );
    }
    assert_eq!(*settings.config(), Config::default());
}

#[test]
fn the_rest_position_is_taken_from_the_pedal() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let request = Request::Measure(REST);
    let refused = Answer::refuse(request, Refusal::NotMeasurable);

    let mut open_switch = pedal_at(750);
    open_switch.switches.pedal_home = true;
    let mut open_wire = pedal_at(750);
    open_wire.analog.accel2 = Millivolts::ZERO;
    // Above 20 % of the supply the supervisor does not take it as released.
    for mut inputs in [open_switch, open_wire, pedal_at(1_100)] {
        assert_eq!(
            settings.answer(request, &mut inputs, &open(), &mut memory),
            refused
        );
        assert_eq!(*settings.config(), Config::default());
    }

    assert_eq!(
        settings.answer(request, &mut pedal_at(750), &open(), &mut memory),
        Answer::Measured {
            id: REST,
            bits: 1_500
        }
    );
    assert_eq!(settings.config().pedal.rest, Fraction::from_percent(15));
}

#[test]
fn the_full_position_is_taken_a_little_below_the_pressed_pedal() {
    let pressed_to = |millivolts| {
        let mut inputs = pedal_at(millivolts);
        inputs.switches.pedal_home = true;
        inputs
    };
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let request = Request::Measure(FULL);

    let mut open_wire = pressed_to(4_200);
    open_wire.analog.accel2 = Millivolts::ZERO;
    // The home switch is closed, a wire is open, and the pedal is not at the floor.
    for mut inputs in [pedal_at(4_200), open_wire, pressed_to(2_500)] {
        assert_eq!(
            settings.answer(request, &mut inputs, &open(), &mut memory),
            Answer::refuse(request, Refusal::NotMeasurable)
        );
        assert_eq!(*settings.config(), Config::default());
    }

    assert_eq!(
        settings.answer(request, &mut pressed_to(4_200), &open(), &mut memory),
        Answer::Measured {
            id: FULL,
            bits: 8_300
        }
    );
    let pedal = settings.config().pedal;
    assert_eq!(pedal.full, Fraction::from_percent(83));
    assert_eq!(pedal.rest, Config::default().pedal.rest);
}

/// The torque has to start above the level that the supervisor takes as released,
/// which the rest position decides together with the pedal map.
#[test]
fn a_rest_position_that_does_not_fit_with_the_pedal_map_is_refused() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    // 10 % of the travel above a rest of 13.6 % is 20.5 % of the supply.
    let start = Request::write(TRAVEL_START, Value::U32(1_000));
    ask(&mut settings, &mut memory, start);

    let request = Request::Measure(REST);
    assert_eq!(
        settings.answer(request, &mut pedal_at(500), &open(), &mut memory),
        Answer::refuse(request, Refusal::Conflict)
    );
    assert_eq!(settings.config().pedal.rest, Config::default().pedal.rest);
}

fn write_odometer(kilometres: u32) -> Request {
    Request::write(ODOMETER, Value::U32(kilometres))
}

fn odometer(memory: &mut Memory) -> Option<Distance> {
    Settings::load(memory, VERSION).odometer()
}

#[test]
fn the_odometer_is_written_only_while_the_car_stands() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let request = write_odometer(84_000);
    for speed in [None, Some(Speed::from_deci_kmh(1))] {
        let last = Outputs { speed, ..open() };
        let mut inputs = Inputs::default();
        assert_eq!(
            settings.answer(request, &mut inputs, &last, &mut memory),
            Answer::refuse(request, Refusal::NotInSafeState)
        );
        assert_eq!(inputs, Inputs::default());
    }
    assert_eq!(odometer(&mut memory), Some(Distance::ZERO));

    let mut inputs = Inputs::default();
    assert_eq!(
        settings.answer(request, &mut inputs, &closed(), &mut memory),
        Answer::Written {
            id: ODOMETER,
            bits: 84_000
        }
    );
    let reading = Some(Distance::from_kilometres(84_000));
    assert_eq!(inputs.new_odometer, reading);
    assert_eq!(odometer(&mut memory), reading);
    // It is no change that has to be saved.
    let Answer::Info(info) = ask(&mut settings, &mut memory, Request::Info) else {
        panic!("no info");
    };
    assert!(!info.unsaved_changes);
}

#[test]
fn an_odometer_that_is_out_of_bounds_or_cannot_be_stored_is_not_in_use() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    for (kilometres, connected, reason) in [
        (1_000_000, true, Refusal::OutOfBounds),
        (999_999, false, Refusal::NotStored),
    ] {
        memory.connected = connected;
        let request = write_odometer(kilometres);
        let mut inputs = Inputs::default();
        assert_eq!(
            settings.answer(request, &mut inputs, &closed(), &mut memory),
            Answer::refuse(request, reason)
        );
        assert_eq!(inputs, Inputs::default());
    }
    memory.connected = true;
    assert_eq!(odometer(&mut memory), Some(Distance::ZERO));
}

#[test]
fn the_odometer_is_read_in_kilometres_and_refused_while_it_is_not_known() {
    let mut memory = Memory::filled(0);
    let mut settings = Settings::load(&mut memory, VERSION);
    let request = Request::Read(ODOMETER);
    for (reading, answer) in [
        (
            Some(Distance::from_metres(12_999)),
            Answer::Read {
                id: ODOMETER,
                bits: 12,
            },
        ),
        (None, Answer::refuse(request, Refusal::NotKnown)),
    ] {
        let last = Outputs {
            odometer: reading,
            ..closed()
        };
        assert_eq!(
            settings.answer(request, &mut Inputs::default(), &last, &mut memory),
            answer
        );
    }
}

/// The parameters and the odometer do not write over each other.
#[test]
fn a_save_and_a_restore_leave_the_odometer_alone() {
    let mut memory = Memory::filled(0);
    save_torque(&mut memory, 120_000);
    let mut settings = Settings::load(&mut memory, VERSION);
    let driven = Outputs {
        odometer: Some(Distance::from_metres(5_000_123)),
        ..open()
    };
    settings.store(&driven, &mut memory);
    settings.store(&driven, &mut memory);
    for request in [Request::Save, Request::RestoreDefaults, Request::Save] {
        ask(&mut settings, &mut memory, request);
    }

    let settings = Settings::load(&mut memory, VERSION);
    assert_eq!(settings.odometer(), driven.odometer);
    assert_eq!(torque(&settings), 150_000);
    assert_eq!(settings.faults(), Faults::new());
}

/// A damaged odometer is no reason to keep the contactors open.
#[test]
fn a_damaged_odometer_is_unknown_and_no_fault() {
    let mut memory = Memory::filled(0);
    memory.bytes[1_024..1_056].fill(0x5a);
    let settings = Settings::load(&mut memory, VERSION);
    assert_eq!(settings.odometer(), None);
    assert_eq!(settings.faults(), Faults::new());
}

/// If the next start went on from zero, one failed read would replace the
/// reading.
#[test]
fn an_odometer_that_could_not_be_read_once_is_still_there() {
    let mut memory = Memory::filled(0);
    let reading = Outputs {
        odometer: Some(Distance::from_metres(1_000)),
        ..open()
    };
    Settings::load(&mut memory, VERSION).store(&reading, &mut memory);

    memory.connected = false;
    let mut settings = Settings::load(&mut memory, VERSION);
    memory.connected = true;
    assert_eq!(settings.odometer(), None);
    let unknown = Outputs {
        odometer: None,
        ..open()
    };
    settings.store(&unknown, &mut memory);
    assert_eq!(odometer(&mut memory), reading.odometer);
}

/// The bytes come from a separate implementation in Python. A change of them
/// loses the reading and the number of the wake in a car that drives.
#[test]
fn the_odometer_and_the_wake_have_these_bytes() {
    const ODOMETER: [u8; 16] = [
        0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x4c, 0x4b, 0xbb, 0xc1, 0x07, 0x78,
        0x46,
    ];
    const WAKE: [u8; 16] = [
        0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x80, 0xbe, 0xc0,
        0xbe,
    ];
    let mut memory = Memory::filled(0);
    let driven = Outputs {
        odometer: Some(Distance::from_metres(5_000_123)),
        ..open()
    };
    Settings::load(&mut memory, VERSION).store(&driven, &mut memory);

    assert_eq!(memory.bytes[1_024..1_040], ODOMETER);
    assert_eq!(memory.bytes[1_056..1_072], WAKE);
}
