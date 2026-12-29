//! What the BMS keeps in its FRAM, and where.
//!
//! A place must stay the same in every version of the firmware, or a new
//! version does not find what an old one stored.

use core::iter::once;
use core::ops::Range;

use embedded_storage::Storage;
use parameters::{
    Access, Parameter, ParameterId, Persistence, Store, StoreError, Table, Value, Values,
};

use crate::inputs::{BOARDS, CELLS_PER_BOARD};
use crate::state_of_charge::{CellEstimate, ChargeEstimate};

/// The size of the FM25V02A in bytes.
pub const CAPACITY: u32 = 32_768;
/// Two copies of 1024 bytes, which hold up to 169 parameters each.
pub const PARAMETERS: Range<u32> = 0..2_048;
/// The stored fault of a broken `V_out` lead.
pub const OUTPUT_LEAD: Range<u32> = 2_048..2_112;
pub const CHARGE: Range<u32> = 2_112..3_392;

const _: () = {
    assert!(PARAMETERS.end <= OUTPUT_LEAD.start);
    assert!(OUTPUT_LEAD.end <= CHARGE.start);
    assert!(CHARGE.end - CHARGE.start == 2 * ChargeStore::COPY as u32);
    assert!(CHARGE.end <= CAPACITY);
};

/// The state of charge in the FRAM. It holds two copies and writes over the
/// older one, so a power loss during a write leaves the one before it.
#[derive(Debug)]
pub struct ChargeStore {
    store: Store<{ Self::COPY }>,
    /// What the memory holds, if that is known.
    stored: Option<ChargeEstimate>,
}

impl ChargeStore {
    const COPY: usize = 640;
    /// `V_slow`, and the charge and the variance of each cell.
    const VALUES: usize = 1 + 2 * BOARDS * CELLS_PER_BOARD;
    /// The format of a copy. The table is never on the bus. Each value is the
    /// bits of an `f32`, and the default is not a number, so a value that is
    /// missing in the copy is refused like a wrong one.
    const TABLE: &'static Table<{ Self::VALUES }> = &Table::new(Self::rows());

    const fn rows() -> [Parameter; Self::VALUES] {
        const fn row(id: u16) -> Parameter {
            Parameter {
                id: ParameterId::new(id),
                name: "",
                unit: "",
                range: parameters::Range::U32 {
                    default: f32::NAN.to_bits(),
                    min: 0,
                    max: u32::MAX,
                },
                access: Access::Always,
                persistence: Persistence::Saved,
            }
        }

        let mut rows = [row(0); Self::VALUES];
        let mut rest = rows.as_mut_slice();
        let mut id = 0;
        while let [first, tail @ ..] = rest {
            id += 1;
            *first = row(id);
            rest = tail;
        }
        rows
    }

    pub const fn new() -> Self {
        Self {
            store: Store::new(CHARGE.start),
            stored: None,
        }
    }

    /// The estimate from before the sleep or the loss of power. `None` when
    /// the memory is blank or does not answer, when no copy is valid, and
    /// when a value is not possible. The filter then starts from the cell
    /// voltages.
    pub fn load<M: Storage>(&mut self, memory: &mut M) -> Option<ChargeEstimate> {
        // Without a valid copy every value has its default, which is refused.
        let (values, _) = self.store.load(memory, Self::TABLE);
        self.stored = Self::decode(&values);
        self.stored
    }

    /// Stores `estimate` if it has changed, which is once a second. Call it
    /// with [`BmsController::estimate`](crate::BmsController::estimate) after
    /// every step. After an error the next call tries again.
    pub fn save<M: Storage>(
        &mut self,
        memory: &mut M,
        estimate: Option<&ChargeEstimate>,
    ) -> Result<(), StoreError<M::Error>> {
        let Some(estimate) = estimate.filter(|estimate| Some(**estimate) != self.stored) else {
            return Ok(());
        };
        // The write may fail halfway.
        self.stored = None;
        let cells = estimate.cells().iter().flatten();
        let numbers = cells.flat_map(|cell| [cell.charge(), cell.variance()]);
        self.store.save(
            memory,
            &Self::encode(once(estimate.slow_voltage()).chain(numbers)),
        )?;
        self.stored = Some(*estimate);
        Ok(())
    }

    fn encode(numbers: impl Iterator<Item = f32>) -> Values<{ Self::VALUES }> {
        let mut values = Values::defaults(Self::TABLE);
        for (row, number) in Self::TABLE.parameters().iter().zip(numbers) {
            values.set_checked(row.id, Value::U32(number.to_bits()));
        }
        values
    }

    fn decode(values: &Values<{ Self::VALUES }>) -> Option<ChargeEstimate> {
        let mut numbers = values
            .iter()
            .map(|(_, value)| f32::from_bits(value.to_bits()));
        let slow = numbers.next()?;
        let mut cells = [[CellEstimate::new(0.0, 0.0)?; CELLS_PER_BOARD]; BOARDS];
        for cell in cells.iter_mut().flatten() {
            *cell = CellEstimate::new(numbers.next()?, numbers.next()?)?;
        }
        ChargeEstimate::new(cells, slow)
    }
}

impl Default for ChargeStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_storage::ReadStorage;

    const COPY: usize = ChargeStore::COPY;
    /// The bytes of a copy that are used.
    const USED: usize = 4 + 2 + 6 * ChargeStore::VALUES + 4;

    #[derive(Debug, PartialEq, Eq)]
    struct MemoryError;

    /// An FRAM that can lose its power during a write.
    #[derive(Clone)]
    struct Memory {
        bytes: Vec<u8>,
        /// Bytes that can still be written.
        power: usize,
        writes: usize,
    }

    impl Memory {
        fn filled(byte: u8) -> Self {
            Self {
                bytes: vec![byte; CAPACITY as usize],
                power: usize::MAX,
                writes: 0,
            }
        }

        /// With `first` as the older copy and `second` as the newer one.
        fn with(first: &ChargeEstimate, second: &ChargeEstimate) -> Self {
            let mut memory = Self::filled(0);
            let mut store = ChargeStore::new();
            store.save(&mut memory, Some(first)).unwrap();
            store.save(&mut memory, Some(second)).unwrap();
            memory
        }

        fn load(&mut self) -> Option<ChargeEstimate> {
            ChargeStore::new().load(self)
        }

        fn copy(&mut self, index: usize) -> &mut [u8] {
            &mut self.bytes[CHARGE.start as usize + index * COPY..][..COPY]
        }
    }

    impl ReadStorage for Memory {
        type Error = MemoryError;

        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), MemoryError> {
            if self.power == 0 {
                return Err(MemoryError);
            }
            bytes.copy_from_slice(&self.bytes[offset as usize..][..bytes.len()]);
            Ok(())
        }

        fn capacity(&self) -> usize {
            self.bytes.len()
        }
    }

    impl Storage for Memory {
        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), MemoryError> {
            self.writes += 1;
            for (address, byte) in (offset as usize..).zip(bytes) {
                if self.power == 0 {
                    return Err(MemoryError);
                }
                self.power -= 1;
                self.bytes[address] = *byte;
            }
            Ok(())
        }
    }

    /// An estimate where every cell is different.
    fn estimate(charge: f32) -> ChargeEstimate {
        let mut cells = [[CellEstimate::new(0.0, 0.0).unwrap(); CELLS_PER_BOARD]; BOARDS];
        for (index, cell) in cells.iter_mut().flatten().enumerate() {
            let index = index as f32;
            *cell = CellEstimate::new(charge + index / 1_000.0, index / 100_000.0).unwrap();
        }
        ChargeEstimate::new(cells, -0.0123).unwrap()
    }

    #[test]
    fn every_value_is_loaded_as_it_was_stored() {
        let mut memory = Memory::filled(0xff);
        let mut store = ChargeStore::new();
        for charge in [0.0, 0.1, 0.5, 0.953] {
            store.save(&mut memory, Some(&estimate(charge))).unwrap();
            assert_eq!(memory.load(), Some(estimate(charge)));
        }
    }

    #[test]
    fn it_writes_only_in_its_own_place() {
        let mut memory = Memory::with(&estimate(0.4), &estimate(0.5));
        memory.copy(0).fill(0);
        memory.copy(1).fill(0);
        assert!(memory.bytes.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn a_blank_or_damaged_memory_has_no_estimate() {
        for byte in [0x00, 0xff, 0x5a] {
            assert_eq!(Memory::filled(byte).load(), None);
        }
        let mut memory = Memory::with(&estimate(0.4), &estimate(0.5));
        memory.power = 0;
        assert_eq!(memory.load(), None);
    }

    #[test]
    fn a_damaged_copy_leaves_the_other_one() {
        for byte in 0..USED {
            let mut memory = Memory::with(&estimate(0.4), &estimate(0.5));
            memory.copy(1)[byte] ^= 1;
            assert_eq!(memory.load(), Some(estimate(0.4)), "byte {byte}");
            memory.copy(0)[byte] ^= 1;
            assert_eq!(memory.load(), None, "byte {byte}");
        }
    }

    #[test]
    fn a_power_loss_during_a_write_loses_one_step_at_most() {
        let [before, last, next] = [0.4, 0.5, 0.6].map(estimate);
        for power in 0..=USED {
            let mut memory = Memory::with(&before, &last);
            let mut store = ChargeStore::new();
            store.load(&mut memory);
            memory.power = power;
            let _ = store.save(&mut memory, Some(&next));
            memory.power = usize::MAX;

            let expected = if power < USED { last } else { next };
            assert_eq!(memory.load(), Some(expected), "after {power} bytes");
            // The next call stores it, also when the write was cut off.
            store.save(&mut memory, Some(&next)).unwrap();
            assert_eq!(memory.load(), Some(next), "after {power} bytes");
        }
    }

    #[test]
    fn only_a_changed_estimate_is_written() {
        let mut memory = Memory::with(&estimate(0.4), &estimate(0.5));
        memory.writes = 0;
        let mut store = ChargeStore::new();
        let loaded = store.load(&mut memory);

        store.save(&mut memory, None).unwrap();
        store.save(&mut memory, loaded.as_ref()).unwrap();
        assert_eq!(memory.writes, 0);
        for _ in 0..100 {
            store.save(&mut memory, Some(&estimate(0.6))).unwrap();
        }
        assert_eq!(memory.writes, 1);
    }

    /// The CRC is right in all of these.
    #[test]
    fn an_impossible_value_counts_as_damaged() {
        // A valid number for `V_slow`, a state of charge and a variance.
        let mut numbers = [0.5; ChargeStore::VALUES];
        let load = |numbers: &[f32]| {
            let mut memory = Memory::filled(0);
            let values = ChargeStore::encode(numbers.iter().copied());
            let store = Store::<COPY>::new(CHARGE.start);
            store.save(&mut memory, &values).unwrap();
            memory.load()
        };
        assert!(load(&numbers).is_some());
        // One value is missing.
        assert_eq!(load(&numbers[1..]), None);

        for index in 0..numbers.len() {
            for wrong in [f32::NAN, f32::INFINITY, -20.0, 20.0] {
                numbers[index] = wrong;
                assert_eq!(load(&numbers), None, "{wrong} at {index}");
            }
            if index > 0 {
                for wrong in [-0.001, 1.001] {
                    numbers[index] = wrong;
                    assert_eq!(load(&numbers), None, "{wrong} at {index}");
                }
            }
            numbers[index] = 0.5;
        }
    }
}
