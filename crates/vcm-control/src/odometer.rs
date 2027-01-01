//! The distance the car has driven: how it is counted, and where it is kept
//! while the VCM sleeps. The `main-firmware` wiki page has the rules under
//! "Odometer".

use ecu_core::{Distance, Instant, Speed};
use embedded_storage::Storage;
use parameters::{
    Access, Loaded, Parameter, ParameterId, Persistence, Range, Store, StoreError, Table, Value,
    Values,
};

/// Adds up the distance from the speed of the car, in either direction.
#[derive(Debug, Clone)]
pub struct Odometer {
    /// `None` when the stored reading could not be read. It then stays
    /// unknown, because counting from zero would replace the real one.
    reading: Option<Distance>,
    /// Driven since the last whole metre, in 0.1 km/h times milliseconds.
    rest: u32,
    last_step: Instant,
}

impl Odometer {
    /// One metre in the unit of `rest`.
    const METRE: u32 = 36_000;

    pub const fn new(now: Instant, reading: Option<Distance>) -> Self {
        Self {
            reading,
            rest: 0,
            last_step: now,
        }
    }

    /// Goes on from `reading`, which the service tool has written.
    pub fn set(&mut self, reading: Distance) {
        self.reading = Some(reading);
        self.rest = 0;
    }

    /// Adds the distance since the last step at `speed`, and returns the
    /// reading. Nothing is added while the speed is not known.
    pub fn step(&mut self, now: Instant, speed: Option<Speed>) -> Option<Distance> {
        let time = now - self.last_step;
        self.last_step = now;
        if let Some(speed) = speed {
            let driven =
                u64::from(self.rest) + u64::from(speed.as_deci_kmh()) * u64::from(time.as_millis());
            let metre = u64::from(Self::METRE);
            // The remainder is below one metre, so it fits.
            self.rest = u32::try_from(driven % metre).unwrap_or(0);
            let metres = u32::try_from(driven / metre).unwrap_or(u32::MAX);
            self.reading = self
                .reading
                .map(|reading| reading + Distance::from_metres(metres));
        }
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
            (Loaded::Saved { .. }, Some(Value::U32(metres))) => Some(Distance::from_metres(metres)),
            _ => None,
        };
        match loaded {
            Loaded::Blank => Some(Distance::ZERO),
            _ => self.stored,
        }
    }

    /// Stores `reading` if it has changed. After an error the next call tries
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

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn deci_kmh(speed: u16) -> Option<Speed> {
        Some(Speed::from_deci_kmh(speed))
    }

    /// Steps of 10 ms from `start` for `seconds`, at one speed.
    fn drive(odometer: &mut Odometer, start: u32, seconds: u32, speed: Option<Speed>) -> u32 {
        for step in 1..=seconds * 100 {
            odometer.step(ms(start.wrapping_add(step * 10)), speed);
        }
        start.wrapping_add(seconds * 1_000)
    }

    #[test]
    fn it_adds_up_the_speed_over_time() {
        for (speed, seconds, expected) in [
            (360, 10, 100),
            (1_000, 3_600, 100_000),
            (1, 3_600, 100),
            (0, 3_600, 0),
        ] {
            let mut odometer = Odometer::new(ms(0), metres(5_000));
            let now = drive(&mut odometer, 0, seconds, deci_kmh(speed));

            assert_eq!(odometer.step(ms(now), None), metres(5_000 + expected));
        }
    }

    /// 0.1 km/h moves the car 0.28 mm in a step.
    #[test]
    fn what_is_left_of_a_metre_is_kept_between_steps() {
        let mut odometer = Odometer::new(ms(0), metres(0));
        let now = drive(&mut odometer, 0, 35, deci_kmh(1));
        assert_eq!(odometer.step(ms(now), None), metres(0));
        // Also while the speed is not known.
        let now = drive(&mut odometer, now, 100, None);
        drive(&mut odometer, now, 1, deci_kmh(1));
        assert_eq!(odometer.reading, metres(1));
    }

    #[test]
    fn nothing_is_added_while_the_speed_is_not_known() {
        let mut odometer = Odometer::new(ms(0), metres(7));
        let now = drive(&mut odometer, 0, 60, None);
        assert_eq!(odometer.reading, metres(7));

        // The minute without a speed is not made up for.
        assert_eq!(odometer.step(ms(now + 10), deci_kmh(1_000)), metres(7));
    }

    #[test]
    fn it_counts_while_the_clock_wraps() {
        let start = u32::MAX - 5_000;
        let mut odometer = Odometer::new(ms(start), metres(0));
        drive(&mut odometer, start, 10, deci_kmh(360));

        assert_eq!(odometer.reading, metres(100));
    }

    #[test]
    fn it_goes_on_from_a_reading_that_is_set() {
        for before in [metres(900), None] {
            let mut odometer = Odometer::new(ms(0), before);
            // 99.9 m, so that a remainder is left.
            let now = drive(&mut odometer, 0, 9, deci_kmh(399));
            odometer.set(Distance::from_kilometres(80_000));
            assert_eq!(odometer.step(ms(now), deci_kmh(0)), metres(80_000_000));
            drive(&mut odometer, now, 10, deci_kmh(360));

            assert_eq!(odometer.reading, metres(80_000_100));
        }
    }

    #[test]
    fn an_unknown_reading_stays_unknown() {
        let mut odometer = Odometer::new(ms(0), None);
        drive(&mut odometer, 0, 100, deci_kmh(1_000));

        assert_eq!(odometer.reading, None);
    }

    #[test]
    fn it_stops_at_the_largest_distance() {
        let mut odometer = Odometer::new(ms(0), metres(u32::MAX - 3));
        drive(&mut odometer, 0, 10, deci_kmh(360));

        assert_eq!(odometer.reading, metres(u32::MAX));
    }

    proptest! {
        #[test]
        fn it_never_decreases(
            start: u32,
            steps in proptest::collection::vec(
                (any::<u32>(), proptest::option::of(any::<u16>())),
                1..200,
            ),
        ) {
            let mut odometer = Odometer::new(ms(0), metres(start));
            let mut before = metres(start);
            for (now, speed) in steps {
                let after = odometer.step(ms(now), speed.map(Speed::from_deci_kmh));

                prop_assert!(after >= before);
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
        let mut odometer = Odometer::new(ms(0), store.load(&mut memory));
        memory.connected = true;
        for second in 1..10 {
            let reading = odometer.step(ms(second * 1_000), deci_kmh(360));
            store.save(&mut memory, reading).unwrap();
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
