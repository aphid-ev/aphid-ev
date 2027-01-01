//! Two copies of the saved parameters in a byte-addressed memory.
//!
//! A save writes over the older copy, so when the power fails during it the
//! newer one is still whole. A copy is, with numbers big-endian:
//!
//! | Bytes | Content |
//! | --- | --- |
//! | 4 | Sequence number, one more than that of the copy before it |
//! | 2 | Number of parameters |
//! | 2 + 4 each | ID and value |
//! | 4 | CRC-32 over everything before it |

use embedded_storage::Storage;

use crate::{CRC, ParameterId, Persistence, Table, Values};

const HEADER_LEN: usize = 6;
const ENTRY_LEN: usize = 6;
const CRC_LEN: usize = 4;

/// Where the two copies are. Each has `COPY` bytes, the second right after
/// the first.
///
/// The place and `COPY` must stay the same in every version of a firmware,
/// or a new version does not find what an old one saved. Choose `COPY` with
/// room for more parameters: 512 bytes hold 83. A table that does not fit
/// does not compile.
#[derive(Debug, Clone, Copy)]
pub struct Store<const COPY: usize> {
    address: u32,
}

/// What [`Store::load`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Loaded {
    /// The newest valid copy. `out_of_bounds` is the first parameter whose
    /// stored value is outside its bounds. Each of those has its default.
    Saved { out_of_bounds: Option<ParameterId> },
    /// Nothing has been saved, as on a new board. The defaults are in use.
    ///
    /// A chip that is not connected can read the same way. The driver has to
    /// tell the two apart, for instance by the chip's ID, and return an
    /// error.
    Blank,
    /// The newest valid copy has values that break the rule of the table, see
    /// [`Table::with_rule`]. The defaults are in use, for every parameter.
    Conflict,
    /// Something has been written, but no copy is valid. The defaults are in
    /// use. Also when the power failed during the very first save.
    Damaged,
    /// The memory returned an error. The defaults are in use.
    Unavailable,
}

/// Why the values were not stored. The copy from the save before is still
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError<E> {
    Memory(E),
    /// The memory did not read back what was written.
    Verify,
}

impl<E> From<E> for StoreError<E> {
    fn from(error: E) -> Self {
        Self::Memory(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    First,
    Second,
}

/// What a slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Blank,
    Damaged,
    Valid { sequence: u32 },
}

/// A valid copy, still in its bytes.
struct SavedCopy<'a> {
    sequence: u32,
    entries: &'a [[u8; ENTRY_LEN]],
}

impl<'a> SavedCopy<'a> {
    /// `None` when the length or the CRC is wrong.
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let (header, rest) = bytes.split_first_chunk::<HEADER_LEN>()?;
        let [a, b, c, d, count_high, count_low] = *header;
        let len = usize::from(u16::from_be_bytes([count_high, count_low])) * ENTRY_LEN;
        let (entries, rest) = rest.split_at_checked(len)?;
        let crc = rest.first_chunk::<CRC_LEN>()?;

        let mut digest = CRC.digest();
        digest.update(header);
        digest.update(entries);
        if digest.finalize() != u32::from_be_bytes(*crc) {
            return None;
        }

        Some(Self {
            sequence: u32::from_be_bytes([a, b, c, d]),
            entries: entries.as_chunks().0,
        })
    }

    /// Writes a copy of `values` to the start of `buffer` and returns that
    /// part.
    fn encode<'b, const N: usize>(
        sequence: u32,
        values: &Values<N>,
        buffer: &'b mut [u8],
    ) -> &'b [u8] {
        let count = values.saved().count() as u16;
        let entries = values.saved().flat_map(|(id, value)| {
            let id = id.get().to_be_bytes();
            id.into_iter().chain(value.to_bits().to_be_bytes())
        });
        let content = sequence
            .to_be_bytes()
            .into_iter()
            .chain(count.to_be_bytes())
            .chain(entries);

        let mut digest = CRC.digest();
        let mut len = 0;
        for (slot, byte) in buffer.iter_mut().zip(content) {
            *slot = byte;
            digest.update(&[byte]);
            len += 1;
        }
        for (slot, byte) in buffer
            .iter_mut()
            .skip(len)
            .zip(digest.finalize().to_be_bytes())
        {
            *slot = byte;
        }

        buffer.get(..len + CRC_LEN).unwrap_or(buffer)
    }
}

impl<const COPY: usize> Store<COPY> {
    /// The copies start at `address` and take `2 * COPY` bytes.
    pub const fn new(address: u32) -> Self {
        Self { address }
    }

    /// The values to start with, and where they come from. A stored ID that
    /// the table does not have is skipped, and a parameter that is not
    /// stored has its default.
    pub fn load<const N: usize, M: Storage>(
        &self,
        memory: &mut M,
        table: &'static Table<N>,
    ) -> (Values<N>, Loaded) {
        let mut values = Values::defaults(table);
        let loaded = self
            .load_into(memory, &mut values)
            .unwrap_or(Loaded::Unavailable);
        if !values.fit_together() {
            return (Values::defaults(table), Loaded::Conflict);
        }

        (values, loaded)
    }

    fn load_into<const N: usize, M: Storage>(
        &self,
        memory: &mut M,
        values: &mut Values<N>,
    ) -> Result<Loaded, M::Error> {
        let mut buffer = [0; COPY];
        let contents = self.contents(memory, &mut buffer)?;
        let Some((slot, _)) = Self::newest(contents) else {
            return Ok(if contents == [Content::Blank; 2] {
                Loaded::Blank
            } else {
                Loaded::Damaged
            });
        };

        memory.read(self.address_of(slot), &mut buffer)?;
        let Some(copy) = SavedCopy::parse(&buffer) else {
            return Ok(Loaded::Damaged);
        };

        let mut out_of_bounds = None;
        for [id_high, id_low, a, b, c, d] in copy.entries.iter().copied() {
            let id = ParameterId::new(u16::from_be_bytes([id_high, id_low]));
            let Some(parameter) = values.table().get(id) else {
                continue;
            };
            if parameter.persistence != Persistence::Saved {
                continue;
            }
            match parameter
                .range
                .checked_from_bits(u32::from_be_bytes([a, b, c, d]))
            {
                Some(value) => {
                    values.set(id, value);
                }
                None => {
                    out_of_bounds.get_or_insert(id);
                }
            }
        }

        Ok(Loaded::Saved { out_of_bounds })
    }

    /// Stores every saved parameter over the older copy, and reads it back.
    pub fn save<const N: usize, M: Storage>(
        &self,
        memory: &mut M,
        values: &Values<N>,
    ) -> Result<(), StoreError<M::Error>> {
        const {
            assert!(
                HEADER_LEN + N * ENTRY_LEN + CRC_LEN <= COPY && N <= u16::MAX as usize,
                "the table does not fit in a copy"
            );
        }

        let mut buffer = [0; COPY];
        // The memory is read again on every save, so that a save after a
        // failed load does not write over the only valid copy.
        let (slot, sequence) = match Self::newest(self.contents(memory, &mut buffer)?) {
            Some((Slot::First, sequence)) => (Slot::Second, sequence.wrapping_add(1)),
            Some((Slot::Second, sequence)) => (Slot::First, sequence.wrapping_add(1)),
            None => (Slot::First, 1),
        };

        let written = SavedCopy::encode(sequence, values, &mut buffer);
        memory.write(self.address_of(slot), written)?;

        let mut read_back = [0; COPY];
        memory.read(self.address_of(slot), &mut read_back)?;
        if read_back.starts_with(written) {
            Ok(())
        } else {
            Err(StoreError::Verify)
        }
    }

    const fn address_of(&self, slot: Slot) -> u32 {
        match slot {
            Slot::First => self.address,
            Slot::Second => self.address + COPY as u32,
        }
    }

    fn contents<M: Storage>(
        &self,
        memory: &mut M,
        buffer: &mut [u8; COPY],
    ) -> Result<[Content; 2], M::Error> {
        let mut read = |slot| {
            memory.read(self.address_of(slot), buffer)?;
            Ok(if let Some(copy) = SavedCopy::parse(buffer) {
                Content::Valid {
                    sequence: copy.sequence,
                }
            } else if [0x00, 0xff]
                .iter()
                .any(|erased| buffer.iter().all(|byte| byte == erased))
            {
                Content::Blank
            } else {
                Content::Damaged
            })
        };

        Ok([read(Slot::First)?, read(Slot::Second)?])
    }

    /// The valid copy with the highest sequence number.
    fn newest([first, second]: [Content; 2]) -> Option<(Slot, u32)> {
        match (first, second) {
            (Content::Valid { sequence: first }, Content::Valid { sequence: second }) => {
                // The difference, so that it also holds when the number wraps.
                Some(if second.wrapping_sub(first).cast_signed() > 0 {
                    (Slot::Second, second)
                } else {
                    (Slot::First, first)
                })
            }
            (Content::Valid { sequence }, _) => Some((Slot::First, sequence)),
            (_, Content::Valid { sequence }) => Some((Slot::Second, sequence)),
            _ => None,
        }
    }
}
