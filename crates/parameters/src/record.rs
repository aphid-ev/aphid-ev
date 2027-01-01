//! A value with its own place in the memory, apart from the parameters.

use core::ops::Range;

use embedded_storage::Storage;

use crate::{Loaded, Store, StoreError, Table, Values};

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
