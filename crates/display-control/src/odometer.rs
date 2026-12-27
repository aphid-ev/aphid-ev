//! The distance the car has driven: how it is counted, and where it is kept
//! while the display is off.

use core::ops::Add;
use ecu_core::Duration;
use embedded_storage::Storage;
use parameters::{
    Access, Loaded, Parameter, ParameterId, Persistence, Range, Store, StoreError, Table, Value,
    Values,
};

/// A distance in metres. It adds up to 4.29 million km and stays there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Distance(u32);

impl Distance {
    pub const ZERO: Self = Self(0);

    pub const fn from_metres(metres: u32) -> Self {
        Self(metres)
    }

    pub const fn as_metres(self) -> u32 {
        self.0
    }

    /// Whole kilometres, as an odometer shows them.
    pub const fn as_kilometres(self) -> u32 {
        self.0 / 1_000
    }
}

impl Add for Distance {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// Adds up the changes of the VCM's distance counter.
#[derive(Debug, Clone)]
pub(crate) struct Odometer {
    /// `None` when the stored reading could not be read. It then stays
    /// unknown, because counting from zero would replace the real one.
    reading: Option<Distance>,
    /// The VCM's counter in the last message, while that is recent.
    counter: Option<u16>,
}

impl Odometer {
    /// The largest change of the counter that is counted, in metres. A
    /// larger one means that the VCM has started again from zero. It is
    /// 144 km/h for [`Odometer::LONGEST_GAP`], and the car is limited to
    /// about 100 km/h.
    const LARGEST_STEP: u16 = 20;
    /// The longest time without a message that `LARGEST_STEP` has room for.
    const LONGEST_GAP: Duration = Duration::from_millis(500);

    pub(crate) const fn new(reading: Option<Distance>) -> Self {
        const {
            assert!(
                crate::VEHICLE_STATUS_TIMEOUT.as_millis() <= Self::LONGEST_GAP.as_millis(),
                "a message can be older than the largest step allows"
            );
        }
        Self {
            reading,
            counter: None,
        }
    }

    /// Takes the VCM's counter and returns the reading. `counter` is `None`
    /// while no recent message has it, and the first one after that only
    /// says where to count from.
    pub(crate) fn follow(&mut self, counter: Option<u16>) -> Option<Distance> {
        if let (Some(before), Some(after)) = (self.counter, counter) {
            let step = after.wrapping_sub(before);
            if step <= Self::LARGEST_STEP {
                let step = Distance::from_metres(step.into());
                self.reading = self.reading.map(|reading| reading + step);
            }
        }
        self.counter = counter;
        self.reading
    }
}

/// The odometer's own place in the FRAM, apart from the parameters. It
/// holds two copies and writes over the older one, so a power loss during a
/// write leaves the reading before it.
#[derive(Debug)]
pub struct OdometerStore {
    store: Store<{ Self::COPY }>,
    /// What the memory holds, if that is known.
    stored: Option<Distance>,
}

impl OdometerStore {
    /// The bytes it takes in the memory.
    pub const LEN: usize = 2 * Self::COPY;
    const COPY: usize = 16;

    const READING: ParameterId = ParameterId::new(1);
    /// The format of the record. This table is never on the bus: there the
    /// odometer is a live parameter in kilometres.
    const TABLE: &'static Table<1> = &Table::new([Parameter {
        id: Self::READING,
        name: "Odometer",
        unit: "m",
        range: Range::U32 {
            default: 0,
            min: 0,
            max: u32::MAX,
        },
        access: Access::Always,
        persistence: Persistence::Saved,
    }]);

    /// A store of [`OdometerStore::LEN`] bytes from `address`. The address
    /// must stay the same in every version of the firmware.
    pub const fn new(address: u32) -> Self {
        Self {
            store: Store::new(address),
            stored: None,
        }
    }

    /// The reading to start with: zero in a new memory, and `None` when the
    /// memory does not answer or has no valid copy.
    pub fn load<M: Storage>(&mut self, memory: &mut M) -> Option<Distance> {
        let (values, loaded) = self.store.load(memory, Self::TABLE);
        self.stored = match (loaded, values.get(Self::READING)) {
            (Loaded::Saved { .. }, Some(Value::U32(metres))) => Some(Distance(metres)),
            _ => None,
        };
        match loaded {
            Loaded::Blank => Some(Distance::ZERO),
            _ => self.stored,
        }
    }

    /// Stores `reading` if it has changed. Call it with
    /// [`Outputs::odometer`](crate::Outputs::odometer) after every step,
    /// before the display goes to sleep. After an error the next call tries
    /// again. An unknown reading is not stored.
    pub fn save<M: Storage>(
        &mut self,
        memory: &mut M,
        reading: Option<Distance>,
    ) -> Result<(), StoreError<M::Error>> {
        let Some(reading) = reading.filter(|reading| Some(*reading) != self.stored) else {
            return Ok(());
        };
        // The write may fail halfway.
        self.stored = None;
        let mut values = Values::defaults(Self::TABLE);
        values.set_checked(Self::READING, Value::U32(reading.as_metres()));
        self.store.save(memory, &values)?;
        self.stored = Some(reading);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_storage::ReadStorage;
    use proptest::prelude::*;

    const fn metres(metres: u32) -> Option<Distance> {
        Some(Distance::from_metres(metres))
    }

    #[test]
    fn the_first_message_only_says_where_to_count_from() {
        let mut odometer = Odometer::new(metres(5_000));

        assert_eq!(odometer.follow(None), metres(5_000));
        assert_eq!(odometer.follow(Some(10)), metres(5_000));
        assert_eq!(odometer.follow(Some(13)), metres(5_003));
        assert_eq!(odometer.follow(Some(13)), metres(5_003));
        assert_eq!(odometer.follow(Some(33)), metres(5_023));
    }

    #[test]
    fn it_counts_from_the_new_value_after_a_gap() {
        let mut odometer = Odometer::new(metres(0));
        odometer.follow(Some(100));
        odometer.follow(None);

        assert_eq!(odometer.follow(Some(110)), metres(0));
        assert_eq!(odometer.follow(Some(111)), metres(1));
    }

    #[test]
    fn it_counts_across_the_wrap_of_the_counter() {
        let mut odometer = Odometer::new(metres(0));
        odometer.follow(Some(u16::MAX - 1));

        assert_eq!(odometer.follow(Some(3)), metres(5));
    }

    #[test]
    fn a_counter_that_starts_again_adds_nothing() {
        for before in [21, 300, 40_000, u16::MAX - 20] {
            let mut odometer = Odometer::new(metres(7));
            odometer.follow(Some(before));

            assert_eq!(odometer.follow(Some(0)), metres(7), "from {before}");
            assert_eq!(odometer.follow(Some(2)), metres(9), "from {before}");
        }
    }

    #[test]
    fn a_step_larger_than_the_limit_adds_nothing() {
        let mut odometer = Odometer::new(metres(0));
        odometer.follow(Some(0));

        assert_eq!(odometer.follow(Some(21)), metres(0));
        assert_eq!(odometer.follow(Some(41)), metres(20));
    }

    #[test]
    fn an_unknown_reading_stays_unknown() {
        let mut odometer = Odometer::new(None);
        odometer.follow(Some(0));

        assert_eq!(odometer.follow(Some(5)), None);
    }

    #[test]
    fn it_stops_at_the_largest_distance() {
        let mut odometer = Odometer::new(metres(u32::MAX - 3));
        odometer.follow(Some(0));

        assert_eq!(odometer.follow(Some(5)), metres(u32::MAX));
    }

    proptest! {
        #[test]
        fn it_never_decreases_and_never_jumps(
            start: u32,
            counters in proptest::collection::vec(any::<Option<u16>>(), 1..200),
        ) {
            let mut odometer = Odometer::new(metres(start));
            let mut before = start;
            for counter in counters {
                let after = odometer.follow(counter).unwrap().as_metres();

                prop_assert!(after >= before);
                prop_assert!(after - before <= 20);
                before = after;
            }
        }
    }

    const ADDRESS: u32 = 8;

    #[derive(Debug, PartialEq, Eq)]
    struct MemoryError;

    /// An FRAM that can lose its connection, or its power during a write.
    #[derive(Clone)]
    struct Memory {
        bytes: Vec<u8>,
        connected: bool,
        /// Bytes that can still be written.
        power: usize,
        writes: usize,
    }

    impl Memory {
        fn filled(byte: u8) -> Self {
            Self {
                bytes: vec![byte; ADDRESS as usize + OdometerStore::LEN],
                connected: true,
                power: usize::MAX,
                writes: 0,
            }
        }

        fn load(&mut self) -> Option<Distance> {
            OdometerStore::new(ADDRESS).load(self)
        }
    }

    impl ReadStorage for Memory {
        type Error = MemoryError;

        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), MemoryError> {
            if !self.connected || self.power == 0 {
                return Err(MemoryError);
            }
            let start = offset as usize;
            bytes.copy_from_slice(&self.bytes[start..start + bytes.len()]);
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
                if !self.connected || self.power == 0 {
                    return Err(MemoryError);
                }
                self.power -= 1;
                self.bytes[address] = *byte;
            }
            Ok(())
        }
    }

    #[test]
    fn a_new_memory_starts_from_zero() {
        for byte in [0x00, 0xff] {
            assert_eq!(Memory::filled(byte).load(), metres(0));
        }
    }

    #[test]
    fn a_stored_reading_is_loaded() {
        let mut memory = Memory::filled(0);
        let mut store = OdometerStore::new(ADDRESS);
        for reading in [0, 1, 123_456_789, u32::MAX] {
            store.save(&mut memory, metres(reading)).unwrap();

            assert_eq!(memory.load(), metres(reading));
        }
    }

    #[test]
    fn only_a_changed_reading_is_written() {
        let mut memory = Memory::filled(0);
        OdometerStore::new(ADDRESS)
            .save(&mut memory, metres(9))
            .unwrap();
        let mut store = OdometerStore::new(ADDRESS);
        let reading = store.load(&mut memory);
        memory.writes = 0;

        store.save(&mut memory, reading).unwrap();
        assert_eq!(memory.writes, 0);
        store.save(&mut memory, metres(10)).unwrap();
        store.save(&mut memory, metres(10)).unwrap();
        assert_eq!(memory.writes, 1);
    }

    /// If it started from zero, one failed read would replace the reading.
    #[test]
    fn a_reading_that_cannot_be_read_is_unknown_and_kept() {
        let mut memory = Memory::filled(0);
        OdometerStore::new(ADDRESS)
            .save(&mut memory, metres(1_000))
            .unwrap();

        memory.connected = false;
        let mut store = OdometerStore::new(ADDRESS);
        let mut odometer = Odometer::new(store.load(&mut memory));
        memory.connected = true;
        for counter in 0..10 {
            store
                .save(&mut memory, odometer.follow(Some(counter)))
                .unwrap();
        }

        assert_eq!(memory.load(), metres(1_000));
    }

    #[test]
    fn a_memory_without_a_valid_copy_is_unknown() {
        assert_eq!(Memory::filled(0x5a).load(), None);
    }

    #[test]
    fn a_power_loss_during_a_write_loses_one_step_at_most() {
        let mut memory = Memory::filled(0);
        let mut store = OdometerStore::new(ADDRESS);
        store.save(&mut memory, metres(1_000)).unwrap();
        store.save(&mut memory, metres(1_001)).unwrap();

        for power in 0..=OdometerStore::COPY {
            let mut memory = memory.clone();
            memory.power = power;
            let mut store = OdometerStore::new(ADDRESS);
            let _ = store.save(&mut memory, metres(1_002));
            memory.power = usize::MAX;

            let reading = memory.load();
            assert!(
                reading == metres(1_001) || reading == metres(1_002),
                "{reading:?} after {power} bytes"
            );
        }
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let mut memory = Memory::filled(0);
        let mut store = OdometerStore::new(ADDRESS);
        store.save(&mut memory, metres(5)).unwrap();

        memory.connected = false;
        assert!(store.save(&mut memory, metres(6)).is_err());
        memory.connected = true;
        store.save(&mut memory, metres(6)).unwrap();

        assert_eq!(memory.load(), metres(6));
    }
}
