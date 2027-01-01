//! The log of the faults in the FRAM.

mod common;

use aphid_can::{Bms, BmsReason, Fault, FaultCode, FaultRecord, TripReason};
use common::memory::Memory;
use ecu_core::{Distance, Duration, Speed};
use parameters::{Answer, LogWord, Refusal};
use vcm_control::fault_log::{FaultLog, NewFault};

const ADDRESS: u32 = 2_048;
const ENTRY: usize = 24;

const TRIP: NewFault = NewFault {
    fault: Fault::BmsTrip,
    bms: Some((Bms::Front, BmsReason::Trip(TripReason::CurrentHigh))),
    since_wake: Duration::from_millis(12_340),
};
const SPEED: Option<Speed> = Some(Speed::from_kmh(80));

/// The odometer tells the entries apart.
fn append(log: &mut FaultLog, memory: &mut Memory, metres: u32) {
    let odometer = Some(Distance::from_metres(metres));
    log.append(memory, &TRIP, 7, SPEED, odometer);
}

fn load(memory: &mut Memory) -> FaultLog {
    FaultLog::load(memory, ADDRESS)
}

fn newest(log: &FaultLog) -> u32 {
    let Ok(Answer::LogInfo { capacity, newest }) = log.info() else {
        panic!("no info");
    };
    assert_eq!(capacity, 128);
    newest
}

/// The entry with this number, as the manager reads it.
fn entry(log: &FaultLog, memory: &mut Memory, number: u32) -> Option<FaultRecord> {
    let place = u8::try_from(number % 128).unwrap();
    let mut words = [0; FaultRecord::WORDS];
    for (word, bits) in (0..).zip(&mut words) {
        let word = LogWord { word, place };
        *bits = match log.word(memory, word) {
            Ok(Answer::LogWord { word: of, bits }) => {
                assert_eq!(of, word);
                bits
            }
            Err(Refusal::NotKnown) => return None,
            other => panic!("{other:?}"),
        };
    }
    FaultRecord::from_words(words).filter(|record| record.number == number)
}

/// The odometer of each entry that can be read, the newest first.
fn metres(memory: &mut Memory) -> Vec<u32> {
    let log = load(memory);
    let newest = newest(&log);
    (newest.saturating_sub(127).max(1)..=newest)
        .rev()
        .filter_map(|number| entry(&log, memory, number)?.odometer)
        .map(Distance::as_metres)
        .collect()
}

#[test]
fn a_new_memory_is_an_empty_log() {
    for byte in [0x00, 0xff] {
        let mut memory = Memory::filled(byte);
        let log = load(&mut memory);

        assert_eq!(newest(&log), 0);
        assert_eq!(log.last_wake(), 0);
        assert!((1..=128).all(|number| entry(&log, &mut memory, number).is_none()));
    }
}

#[test]
fn an_entry_is_read_as_it_was_stored() {
    let mut memory = Memory::filled(0);
    let mut log = load(&mut memory);
    append(&mut log, &mut memory, 84_000_123);
    let lever = NewFault {
        fault: Fault::GearLever,
        bms: None,
        since_wake: Duration::ZERO,
    };
    log.append(&mut memory, &lever, 8, None, None);

    let log = load(&mut memory);
    assert_eq!(newest(&log), 2);
    assert_eq!(log.last_wake(), 8);
    assert_eq!(
        entry(&log, &mut memory, 1),
        Some(FaultRecord {
            number: 1,
            code: FaultCode::Known(Fault::BmsTrip),
            bms: TRIP.bms,
            speed: SPEED,
            wake: 7,
            since_wake: TRIP.since_wake,
            odometer: Some(Distance::from_metres(84_000_123)),
        })
    );
    assert_eq!(
        entry(&log, &mut memory, 2),
        Some(FaultRecord {
            number: 2,
            code: FaultCode::Known(Fault::GearLever),
            bms: None,
            speed: None,
            wake: 8,
            since_wake: Duration::ZERO,
            odometer: None,
        })
    );
}

#[test]
fn the_newest_entry_replaces_the_oldest_in_a_full_log() {
    let mut memory = Memory::filled(0);
    for number in 1..=300 {
        // Also when the VCM starts again between two of them.
        let mut log = load(&mut memory);
        append(&mut log, &mut memory, number);
        assert_eq!(newest(&log), number);
    }

    assert!(metres(&mut memory).into_iter().eq((173..=300).rev()));
}

/// Nothing outside its place is written, also not by a clear.
#[test]
fn the_log_stays_within_its_place() {
    let mut memory = Memory::filled(0x5a);
    let mut log = load(&mut memory);
    for number in 1..=130 {
        append(&mut log, &mut memory, number);
    }
    log.clear(&mut memory).unwrap();

    let end = ADDRESS + FaultLog::LEN;
    for (address, byte) in (0..).zip(&memory.bytes) {
        let inside = (ADDRESS..end).contains(&address);
        assert_eq!(*byte, if inside { 0 } else { 0x5a }, "{address}");
    }
}

/// In a log with room, and in a full one, where the oldest was to be replaced.
#[test]
fn a_power_loss_during_a_write_loses_that_entry_at_most() {
    for before in [3, 128] {
        let mut memory = Memory::filled(0);
        let mut log = load(&mut memory);
        (1..=before).for_each(|number| append(&mut log, &mut memory, number));
        let next = before + 1;
        let kept = next.saturating_sub(127).max(1);

        for written in 0..=ENTRY {
            let mut memory = memory.clone();
            let mut log = load(&mut memory);
            memory.power = Some(written);
            append(&mut log, &mut memory, next);
            memory.power = None;

            let entries = metres(&mut memory);
            let rest = (kept..=before).rev();
            if written == ENTRY {
                assert!(entries.into_iter().eq([next].into_iter().chain(rest)));
            } else {
                // The oldest is still whole until the first byte that differs.
                assert!(entries.starts_with(&rest.collect::<Vec<_>>()));
            }
            // The next fault is stored as usual.
            let mut log = load(&mut memory);
            append(&mut log, &mut memory, 1_000);
            assert_eq!(metres(&mut memory)[0], 1_000, "after {written} bytes");
        }
    }
}

#[test]
fn a_damaged_entry_does_not_hide_the_others() {
    let mut memory = Memory::filled(0);
    let mut log = load(&mut memory);
    (1..=5).for_each(|number| append(&mut log, &mut memory, number));
    for byte in 0..ENTRY {
        let mut memory = memory.clone();
        memory.bytes[ADDRESS as usize + 3 * 32 + byte] ^= 0x10;

        assert_eq!(metres(&mut memory), [5, 4, 2, 1], "byte {byte}");
    }
}

#[test]
fn a_cleared_log_is_empty_and_goes_on() {
    let mut memory = Memory::filled(0);
    let mut log = load(&mut memory);
    (1..=200).for_each(|number| append(&mut log, &mut memory, number));

    assert_eq!(log.clear(&mut memory), Ok(Answer::LogCleared));
    assert_eq!(newest(&log), 0);
    assert_eq!(metres(&mut memory), []);
    append(&mut log, &mut memory, 9);
    assert_eq!(metres(&mut memory), [9]);
}

#[test]
fn a_memory_that_does_not_answer_loses_only_new_entries() {
    let mut memory = Memory::filled(0);
    let mut log = load(&mut memory);
    append(&mut log, &mut memory, 1);

    memory.connected = false;
    append(&mut log, &mut memory, 2);
    let word = LogWord { word: 0, place: 1 };
    assert_eq!(log.word(&mut memory, word), Err(Refusal::NotKnown));
    assert_eq!(log.clear(&mut memory), Err(Refusal::NotStored));
    memory.connected = true;
    append(&mut log, &mut memory, 3);
    assert_eq!(metres(&mut memory), [3, 1]);

    // It did not answer at start, so the last number is not known.
    memory.connected = false;
    let mut log = load(&mut memory);
    memory.connected = true;
    append(&mut log, &mut memory, 4);
    assert_eq!(log.info(), Err(Refusal::NotKnown));
    assert_eq!(metres(&mut memory), [3, 1]);
}

#[test]
fn a_word_outside_the_log_is_refused() {
    let mut memory = Memory::filled(0);
    let mut log = load(&mut memory);
    append(&mut log, &mut memory, 1);
    for (word, place) in [(5, 1), (0, 128), (255, 255)] {
        let word = LogWord { word, place };
        assert_eq!(log.word(&mut memory, word), Err(Refusal::OutOfBounds));
    }
}
