//! What the BMS keeps in its FRAM, and where.
//!
//! A place must stay the same in every version of the firmware, or a new
//! version does not find what an old one stored.

use core::iter::once;
use core::ops::Range;

use embedded_storage::Storage;
use parameters::{
    Access, Loaded, Parameter, ParameterId, Persistence, Store, StoreError, Table, Value, Values,
};

use crate::inputs::{BOARDS, CELLS_PER_BOARD};
use crate::state_of_charge::{CellEstimate, ChargeEstimate};
use crate::voltages::LeadState;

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
    assert!(CHARGE.end <= CAPACITY);
};

/// A value with its own place in the FRAM, stored as `N` numbers of 32 bits.
pub trait Record<const N: usize>: Copy + PartialEq {
    const PLACE: Range<u32>;
    /// The format of a copy. The table is never on the bus. Every default is
    /// a number that `decode` refuses, so a number that is missing in the
    /// copy counts as a wrong one.
    const TABLE: &'static Table<N>;
    /// What a new FRAM stands for.
    const BLANK: Option<Self>;

    fn encode(self) -> Values<N>;

    /// `None` when a number is not possible.
    fn decode(values: &Values<N>) -> Option<Self>;
}

/// A [`Record`] in the FRAM. It holds two copies of `COPY` bytes and writes
/// over the older one, so a power loss during a write leaves the one before
/// it.
#[derive(Debug)]
pub struct RecordStore<T, const N: usize, const COPY: usize> {
    store: Store<COPY>,
    /// What the memory holds, if that is known.
    stored: Option<T>,
}

/// The state of charge, which changes once a second.
pub type ChargeStore = RecordStore<ChargeEstimate, CHARGE_NUMBERS, 640>;
/// Whether the lead that measures the output voltage is broken.
pub type LeadStore = RecordStore<LeadState, 1, 32>;

impl<T: Record<N>, const N: usize, const COPY: usize> RecordStore<T, N, COPY> {
    pub const fn new() -> Self {
        const {
            assert!(
                T::PLACE.end - T::PLACE.start == 2 * COPY as u32,
                "the two copies do not fill their place"
            );
        }
        Self {
            store: Store::new(T::PLACE.start),
            stored: None,
        }
    }

    /// The value from before the sleep or the loss of power. `None` when the
    /// memory does not answer, when no copy is valid, and when a number in it
    /// is not possible.
    pub fn load<M: Storage>(&mut self, memory: &mut M) -> Option<T> {
        let (values, loaded) = self.store.load(memory, T::TABLE);
        self.stored = match loaded {
            Loaded::Saved { .. } => T::decode(&values),
            Loaded::Blank => T::BLANK,
            Loaded::Conflict | Loaded::Damaged | Loaded::Unavailable => None,
        };
        self.stored
    }

    /// Stores `value` if it has changed. Call it after every step. After an
    /// error the next call tries again. A value that is not known is not
    /// stored.
    pub fn save<M: Storage>(
        &mut self,
        memory: &mut M,
        value: Option<T>,
    ) -> Result<(), StoreError<M::Error>> {
        let Some(value) = value.filter(|value| Some(*value) != self.stored) else {
            return Ok(());
        };
        // The write may fail halfway.
        self.stored = None;
        self.store.save(memory, &value.encode())?;
        self.stored = Some(value);
        Ok(())
    }
}

impl<T: Record<N>, const N: usize, const COPY: usize> Default for RecordStore<T, N, COPY> {
    fn default() -> Self {
        Self::new()
    }
}

/// `V_slow`, and the charge and the variance of each cell.
const CHARGE_NUMBERS: usize = 1 + 2 * BOARDS * CELLS_PER_BOARD;

impl ChargeEstimate {
    const fn rows() -> [Parameter; CHARGE_NUMBERS] {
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

        let mut rows = [row(0); CHARGE_NUMBERS];
        let mut rest = rows.as_mut_slice();
        let mut id = 0;
        while let [first, tail @ ..] = rest {
            id += 1;
            *first = row(id);
            rest = tail;
        }
        rows
    }

    fn values(numbers: impl Iterator<Item = f32>) -> Values<CHARGE_NUMBERS> {
        let mut values = Values::defaults(Self::TABLE);
        for (row, number) in Self::TABLE.parameters().iter().zip(numbers) {
            values.set_checked(row.id, Value::U32(number.to_bits()));
        }
        values
    }
}

/// Each number is the bits of an `f32`. Without a valid copy the filter
/// starts from the cell voltages.
impl Record<CHARGE_NUMBERS> for ChargeEstimate {
    const PLACE: Range<u32> = CHARGE;
    const TABLE: &'static Table<CHARGE_NUMBERS> = &Table::new(Self::rows());
    const BLANK: Option<Self> = None;

    fn encode(self) -> Values<CHARGE_NUMBERS> {
        let cells = self.cells().iter().flatten();
        let numbers = cells.flat_map(|cell| [cell.charge(), cell.variance()]);
        Self::values(once(self.slow_voltage()).chain(numbers))
    }

    fn decode(values: &Values<CHARGE_NUMBERS>) -> Option<Self> {
        let mut numbers = values
            .iter()
            .map(|(_, value)| f32::from_bits(value.to_bits()));
        let slow = numbers.next()?;
        let mut cells = [[CellEstimate::new(0.0, 0.0)?; CELLS_PER_BOARD]; BOARDS];
        for cell in cells.iter_mut().flatten() {
            *cell = CellEstimate::new(numbers.next()?, numbers.next()?)?;
        }
        Self::new(cells, slow)
    }
}

impl LeadState {
    const ID: ParameterId = ParameterId::new(1);
    const INTACT: u32 = 1;
    const BROKEN: u32 = 2;
}

/// Safety-relevant: a broken lead that is forgotten reads 0 V, which passes
/// the check for a welded contactor.
///
/// A new FRAM stands for an intact lead. The first write is then the one of a
/// fault, and a power loss during it leaves a damaged memory and not a blank
/// one.
impl Record<1> for LeadState {
    const PLACE: Range<u32> = OUTPUT_LEAD;
    const TABLE: &'static Table<1> = &Table::new([Parameter {
        id: Self::ID,
        name: "",
        unit: "",
        range: parameters::Range::U32 {
            default: 0,
            min: 0,
            max: Self::BROKEN,
        },
        access: Access::Always,
        persistence: Persistence::Saved,
    }]);
    const BLANK: Option<Self> = Some(Self::Intact);

    fn encode(self) -> Values<1> {
        let number = match self {
            Self::Intact => Self::INTACT,
            Self::Broken => Self::BROKEN,
        };
        let mut values = Values::defaults(Self::TABLE);
        values.set_checked(Self::ID, Value::U32(number));
        values
    }

    fn decode(values: &Values<1>) -> Option<Self> {
        match values.get(Self::ID)? {
            Value::U32(Self::INTACT) => Some(Self::Intact),
            Value::U32(Self::BROKEN) => Some(Self::Broken),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use embedded_storage::ReadStorage;

    const COPY: usize = 640;
    /// The bytes of a copy that are used.
    const USED: usize = 4 + 2 + 6 * CHARGE_NUMBERS + 4;

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) struct MemoryError;

    /// An FRAM that can lose its power during a write.
    #[derive(Clone)]
    pub(crate) struct Memory {
        bytes: Vec<u8>,
        /// Bytes that can still be written.
        power: usize,
        writes: usize,
    }

    impl Memory {
        pub(crate) fn filled(byte: u8) -> Self {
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
            store.save(&mut memory, Some(*first)).unwrap();
            store.save(&mut memory, Some(*second)).unwrap();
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
            store.save(&mut memory, Some(estimate(charge))).unwrap();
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
            let _ = store.save(&mut memory, Some(next));
            memory.power = usize::MAX;

            let expected = if power < USED { last } else { next };
            assert_eq!(memory.load(), Some(expected), "after {power} bytes");
            // The next call stores it, also when the write was cut off.
            store.save(&mut memory, Some(next)).unwrap();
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
        store.save(&mut memory, loaded).unwrap();
        assert_eq!(memory.writes, 0);
        for _ in 0..100 {
            store.save(&mut memory, Some(estimate(0.6))).unwrap();
        }
        assert_eq!(memory.writes, 1);
    }

    /// The CRC is right in all of these.
    #[test]
    fn an_impossible_value_counts_as_damaged() {
        // A valid number for `V_slow`, a state of charge and a variance.
        let mut numbers = [0.5; CHARGE_NUMBERS];
        let load = |numbers: &[f32]| {
            let mut memory = Memory::filled(0);
            let values = ChargeEstimate::values(numbers.iter().copied());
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

    const LEAD_USED: usize = 4 + 2 + 6 + 4;

    impl Memory {
        fn lead(&mut self) -> Option<LeadState> {
            LeadStore::new().load(self)
        }
    }

    #[test]
    fn a_broken_lead_is_remembered_until_it_is_cleared() {
        let mut memory = Memory::filled(0xff);
        for state in [LeadState::Broken, LeadState::Intact, LeadState::Broken] {
            LeadStore::new().save(&mut memory, Some(state)).unwrap();
            assert_eq!(memory.lead(), Some(state));
        }
        // It writes only in its own place.
        memory.bytes[OUTPUT_LEAD.start as usize..OUTPUT_LEAD.end as usize].fill(0xff);
        assert!(memory.bytes.iter().all(|byte| *byte == 0xff));
    }

    #[test]
    fn a_new_memory_has_an_intact_lead_and_is_not_written() {
        for byte in [0x00, 0xff] {
            let mut memory = Memory::filled(byte);
            let mut store = LeadStore::new();
            let loaded = store.load(&mut memory);
            assert_eq!(loaded, Some(LeadState::Intact));
            store.save(&mut memory, loaded).unwrap();
            assert_eq!(memory.writes, 0);
        }
    }

    #[test]
    fn a_lead_without_a_valid_copy_is_unknown_and_not_written() {
        let mut damaged = Memory::filled(0x5a);
        let mut silent = Memory::filled(0);
        silent.power = 0;
        for memory in [&mut damaged, &mut silent] {
            let mut store = LeadStore::new();
            assert_eq!(store.load(memory), None);
            memory.power = usize::MAX;
            store.save(memory, None).unwrap();
            assert_eq!(memory.writes, 0);
            // A fault that is found later is stored.
            store.save(memory, Some(LeadState::Broken)).unwrap();
            assert_eq!(memory.lead(), Some(LeadState::Broken));
        }
    }

    /// The first fault on a new board. A blank memory stands for an intact
    /// lead, so it must not stay blank. A copy begins with three bytes of
    /// zero, and before the fourth nothing has changed in a memory of zeros.
    #[test]
    fn a_power_loss_during_the_first_fault_gives_an_unknown_lead() {
        for (blank, unchanged) in [(0x00, 3), (0xff, 0)] {
            for power in 0..=LEAD_USED {
                let mut memory = Memory::filled(blank);
                let mut store = LeadStore::new();
                store.load(&mut memory);
                memory.power = power;
                let _ = store.save(&mut memory, Some(LeadState::Broken));
                memory.power = usize::MAX;

                let expected = match power {
                    LEAD_USED => Some(LeadState::Broken),
                    _ if power <= unchanged => Some(LeadState::Intact),
                    _ => None,
                };
                assert_eq!(memory.lead(), expected, "{blank}, {power} bytes");
            }
        }
    }

    /// After a repair, when both copies have been written.
    #[test]
    fn a_power_loss_during_a_later_fault_leaves_the_state_before_it() {
        for power in 0..=LEAD_USED {
            let mut memory = Memory::filled(0);
            let mut store = LeadStore::new();
            for state in [LeadState::Broken, LeadState::Intact] {
                store.save(&mut memory, Some(state)).unwrap();
            }
            memory.power = power;
            let _ = store.save(&mut memory, Some(LeadState::Broken));
            memory.power = usize::MAX;

            let expected = if power < LEAD_USED {
                LeadState::Intact
            } else {
                LeadState::Broken
            };
            assert_eq!(memory.lead(), Some(expected), "after {power} bytes");
            // The BMS still knows it when it has not restarted.
            store.save(&mut memory, Some(LeadState::Broken)).unwrap();
            assert_eq!(memory.lead(), Some(LeadState::Broken));
        }
    }
}
