//! What is in the memory, and what survives a power loss.

mod common;

use common::*;
use parameters::{
    Access, EcuState, Loaded, Parameter, ParameterId, Persistence, Range, Request, Server, Store,
    StoreError, Table, Value, Values,
};

const SAVED: Loaded = Loaded::Saved {
    out_of_bounds: None,
};

/// The defaults with another pedal value.
fn with_pedal(millivolts: u32) -> Values<4> {
    let mut server = Server::new(Values::defaults(&TABLE), VERSION);
    let _ = server.handle(
        Request::write(PEDAL, Value::U32(millivolts)),
        EcuState::Safe,
    );
    server.values().clone()
}

fn pedal(memory: &mut Memory) -> (Option<Value>, Loaded) {
    let (values, loaded) = STORE.load(memory, &TABLE);
    (values.get(PEDAL), loaded)
}

/// The bytes come from a separate implementation in Python.
#[test]
fn a_copy_has_these_bytes() {
    let mut memory = Memory::blank();

    STORE.save(&mut memory, &Values::defaults(&TABLE)).unwrap();

    assert_eq!(memory.copy(0)[..COPY_BYTES.len()], COPY_BYTES);
    assert!(memory.copy(1).iter().all(|byte| *byte == 0));
    assert!(memory.bytes[..ADDRESS as usize].iter().all(|b| *b == 0));
}

#[test]
fn saves_alternate_and_the_newest_is_loaded() {
    let mut memory = Memory::blank();

    for millivolts in 1..=5 {
        let other = memory.copy(millivolts as usize % 2).to_vec();
        STORE.save(&mut memory, &with_pedal(millivolts)).unwrap();

        assert_eq!(memory.copy(millivolts as usize % 2), other);
        assert_eq!(pedal(&mut memory), (Some(Value::U32(millivolts)), SAVED));
    }
}

#[test]
fn a_power_loss_after_any_byte_leaves_the_old_or_the_new_values() {
    let old = (Some(Value::U32(1_000)), SAVED);
    let new = (Some(Value::U32(2_000)), SAVED);

    // With one copy in the memory, and with two.
    for earlier_saves in [&[1_000][..], &[900, 1_000]] {
        let mut before = Memory::blank();
        for millivolts in earlier_saves {
            STORE.save(&mut before, &with_pedal(*millivolts)).unwrap();
        }

        for written in 0..=COPY_BYTES.len() {
            let mut memory = before.clone();
            memory.power = Some(written);
            // The read back needs power too, so even a full write fails.
            assert_eq!(
                STORE.save(&mut memory, &with_pedal(2_000)),
                Err(StoreError::Memory(MemoryError))
            );
            memory.power = None;

            let expected = if written == COPY_BYTES.len() {
                new
            } else {
                old
            };
            assert_eq!(pedal(&mut memory), expected, "after {written} bytes");

            // The next save works, whatever was left behind.
            STORE.save(&mut memory, &with_pedal(3_000)).unwrap();
            assert_eq!(pedal(&mut memory), (Some(Value::U32(3_000)), SAVED));
        }
    }
}

#[test]
fn a_power_loss_during_the_first_save_leaves_the_defaults() {
    for written in 0..COPY_BYTES.len() {
        let mut memory = Memory::blank();
        memory.power = Some(written);
        let _ = STORE.save(&mut memory, &with_pedal(2_000));
        memory.power = None;

        let (value, loaded) = pedal(&mut memory);

        assert_eq!(value, Some(Value::U32(500)));
        assert!(matches!(loaded, Loaded::Blank | Loaded::Damaged));
    }
}

#[test]
fn a_blank_memory_is_not_a_damaged_one() {
    let defaults = Some(Value::U32(500));

    for erased in [0x00, 0xff] {
        let mut memory = Memory::filled(erased);
        assert_eq!(pedal(&mut memory), (defaults, Loaded::Blank));

        memory.flip(1, COPY - 1);
        assert_eq!(pedal(&mut memory), (defaults, Loaded::Damaged));
    }
}

#[test]
fn a_flipped_bit_in_the_only_copy_is_damage() {
    let mut saved = Memory::blank();
    STORE.save(&mut saved, &with_pedal(1_000)).unwrap();

    for offset in 0..COPY_BYTES.len() {
        let mut memory = saved.clone();
        memory.flip(0, offset);

        assert_eq!(pedal(&mut memory), (Some(Value::U32(500)), Loaded::Damaged));
    }
}

#[test]
fn a_memory_that_does_not_answer_gives_the_defaults() {
    let mut memory = Memory::blank();
    STORE.save(&mut memory, &with_pedal(1_000)).unwrap();
    memory.connected = false;

    assert_eq!(
        pedal(&mut memory),
        (Some(Value::U32(500)), Loaded::Unavailable)
    );
}

#[test]
fn a_byte_that_does_not_stick_fails_the_save_and_keeps_the_old_values() {
    let mut memory = Memory::blank();
    STORE.save(&mut memory, &with_pedal(1_000)).unwrap();
    // The last byte of the pedal value in the second copy.
    memory.stuck = Some(ADDRESS as usize + COPY + 11);

    assert_eq!(
        STORE.save(&mut memory, &with_pedal(2_001)),
        Err(StoreError::Verify)
    );
    assert_eq!(pedal(&mut memory), (Some(Value::U32(1_000)), SAVED));
}

#[test]
fn a_live_parameter_is_not_stored() {
    let mut memory = Memory::blank();
    let mut server = Server::new(Values::defaults(&TABLE), VERSION);
    server.update_live(ODOMETER, Value::U32(77)).unwrap();

    STORE.save(&mut memory, server.values()).unwrap();

    let (values, loaded) = STORE.load(&mut memory, &TABLE);
    assert_eq!(loaded, SAVED);
    assert_eq!(values.get(ODOMETER), Some(Value::U32(0)));
}

/// A later firmware: the temperature is gone, the pedal has a lower limit,
/// the fan is stored by the application and there is a new parameter.
#[test]
fn a_later_firmware_loads_what_it_still_knows() {
    const NEW: ParameterId = ParameterId::new(7);
    static LATER: Table<3> = Table::new([
        Parameter {
            range: Range::U32 {
                default: 600,
                min: 0,
                max: 900,
            },
            ..PEDAL_ROW
        },
        Parameter {
            persistence: Persistence::Live,
            ..FAN_ROW
        },
        Parameter {
            id: NEW,
            name: "New",
            unit: "",
            range: Range::I32 {
                default: 3,
                min: 0,
                max: 9,
            },
            access: Access::Always,
            persistence: Persistence::Saved,
        },
    ]);
    let mut memory = Memory::blank();
    let mut server = Server::new(with_pedal(800), VERSION);
    let _ = server.handle(Request::write(FAN, Value::Bool(false)), EcuState::Safe);
    STORE.save(&mut memory, server.values()).unwrap();

    let (values, loaded) = STORE.load(&mut memory, &LATER);
    assert_eq!(loaded, SAVED);
    assert_eq!(values.get(PEDAL), Some(Value::U32(800)));
    assert_eq!(values.get(FAN), Some(Value::Bool(true)));
    assert_eq!(values.get(NEW), Some(Value::I32(3)));

    STORE.save(&mut memory, &with_pedal(1_000)).unwrap();
    let (values, loaded) = STORE.load(&mut memory, &LATER);
    assert_eq!(
        loaded,
        Loaded::Saved {
            out_of_bounds: Some(PEDAL)
        }
    );
    assert_eq!(values.get(PEDAL), Some(Value::U32(600)));
}

/// A number of entries that runs past the copy, with zeros after it.
#[test]
fn a_length_past_the_end_is_damage() {
    let mut memory = Memory::blank();
    memory.bytes[ADDRESS as usize + 4] = 0xff;

    assert_eq!(pedal(&mut memory).1, Loaded::Damaged);
}

#[test]
fn a_table_may_fill_its_copy() {
    /// Exactly 6 + 4 * 6 + 4 bytes.
    const TIGHT: Store<34> = Store::new(0);
    let mut memory = Memory::blank();

    TIGHT.save(&mut memory, &with_pedal(1)).unwrap();
    TIGHT.save(&mut memory, &with_pedal(2)).unwrap();

    let (values, _) = TIGHT.load(&mut memory, &TABLE);
    assert_eq!(values.get(PEDAL), Some(Value::U32(2)));
}

/// As after an update to a firmware with a new rule.
#[test]
fn values_that_break_the_rule_of_the_table_are_replaced_by_the_defaults() {
    static STRICTER: Table<4> = Table::new([PEDAL_ROW, TEMPERATURE_ROW, FAN_ROW, ODOMETER_ROW])
        .with_rule(|values| {
            values.get(FAN) == Some(Value::Bool(true)) || values.get(PEDAL) == Some(Value::U32(700))
        });
    let mut server = Server::new(Values::defaults(&TABLE), VERSION);
    let mut memory = Memory::blank();
    for (id, value) in [
        (FAN, Value::Bool(false)),
        (TEMPERATURE, Value::I32(-100)),
        (PEDAL, Value::U32(700)),
    ] {
        let _ = server.handle(Request::write(id, value), EcuState::Safe);
        let _ = server.save(&STORE, &mut memory);
        let (values, loaded) = STORE.load(&mut memory, &STRICTER);
        if id == PEDAL {
            assert_eq!(loaded, SAVED);
            assert_eq!(values.get(TEMPERATURE), Some(Value::I32(-100)));
        } else {
            assert_eq!(loaded, Loaded::Conflict);
            for parameter in STRICTER.parameters() {
                assert_eq!(values.get(parameter.id), Some(parameter.range.default()));
            }
        }
    }
}
