//! A value with its own place in the memory.

mod common;

use common::*;
use core::ops::Range;
use parameters::{
    Access, Parameter, ParameterId, Persistence, Record, RecordStore, StoreError, Table, Value,
    Values,
};

const ID: ParameterId = ParameterId::new(1);
const LEN: usize = 16;
const PLACE: Range<u32> = ADDRESS..ADDRESS + 2 * LEN as u32;

/// An even number.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Even(u32);

impl Record<1> for Even {
    const PLACE: Range<u32> = PLACE;
    const TABLE: &'static Table<1> = &Table::new([Parameter {
        id: ID,
        name: "",
        unit: "",
        range: parameters::Range::U32 {
            default: 1,
            min: 0,
            max: u32::MAX,
        },
        access: Access::Always,
        persistence: Persistence::Saved,
    }]);
    const BLANK: Option<Self> = Some(Self(0));

    fn encode(self) -> Values<1> {
        let mut values = Values::defaults(Self::TABLE);
        values.set_checked(ID, Value::U32(self.0));
        values
    }

    fn decode(values: &Values<1>) -> Option<Self> {
        match values.get(ID)? {
            Value::U32(number) if number.is_multiple_of(2) => Some(Self(number)),
            _ => None,
        }
    }
}

type EvenStore = RecordStore<Even, 1, LEN>;

fn load(memory: &mut Memory) -> Option<Even> {
    EvenStore::new().load(memory)
}

#[test]
fn a_blank_memory_has_the_value_of_a_new_one() {
    for byte in [0x00, 0xff] {
        assert_eq!(load(&mut Memory::filled(byte)), Some(Even(0)));
    }
}

#[test]
fn a_value_is_loaded_as_it_was_stored_and_stays_in_its_place() {
    let mut memory = Memory::filled(0xff);
    let mut store = EvenStore::new();
    for number in [2, 123_456_788, 0, u32::MAX - 1] {
        store.save(&mut memory, Some(Even(number))).unwrap();
        assert_eq!(load(&mut memory), Some(Even(number)));
    }
    memory.bytes[PLACE.start as usize..PLACE.end as usize].fill(0xff);
    assert!(memory.bytes.iter().all(|byte| *byte == 0xff));
}

#[test]
fn a_memory_without_a_possible_value_is_unknown() {
    assert_eq!(load(&mut Memory::filled(0x5a)), None);
    let mut silent = Memory::blank();
    silent.connected = false;
    assert_eq!(load(&mut silent), None);

    // The CRC is right, but the number is odd.
    let mut memory = Memory::blank();
    EvenStore::new().save(&mut memory, Some(Even(3))).unwrap();
    assert_eq!(load(&mut memory), None);
}

/// An unknown value and one that is stored already are not written.
#[test]
fn only_a_changed_value_is_written() {
    let mut memory = Memory::blank();
    EvenStore::new().save(&mut memory, Some(Even(4))).unwrap();
    let mut store = EvenStore::new();
    let loaded = store.load(&mut memory);

    memory.connected = false;
    assert_eq!(store.save(&mut memory, None), Ok(()));
    assert_eq!(store.save(&mut memory, loaded), Ok(()));
    let failed = store.save(&mut memory, Some(Even(6)));
    assert!(matches!(failed, Err(StoreError::Memory(MemoryError))));
}

#[test]
fn a_failed_write_is_tried_again() {
    let mut memory = Memory::blank();
    let mut store = EvenStore::new();
    store.save(&mut memory, Some(Even(4))).unwrap();

    memory.connected = false;
    assert!(store.save(&mut memory, Some(Even(6))).is_err());
    memory.connected = true;
    store.save(&mut memory, Some(Even(6))).unwrap();
    assert_eq!(load(&mut memory), Some(Even(6)));
}

#[test]
fn a_power_loss_during_a_write_leaves_the_value_before_it() {
    let mut memory = Memory::blank();
    let mut store = EvenStore::new();
    for number in [2, 4] {
        store.save(&mut memory, Some(Even(number))).unwrap();
    }

    for power in 0..=LEN {
        let mut memory = memory.clone();
        let mut store = EvenStore::new();
        store.load(&mut memory);
        memory.power = Some(power);
        let _ = store.save(&mut memory, Some(Even(6)));
        memory.power = None;

        let expected = if power < LEN { 4 } else { 6 };
        assert_eq!(load(&mut memory), Some(Even(expected)), "{power} bytes");
    }
}
