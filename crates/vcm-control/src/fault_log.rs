//! The log of the faults in the FRAM, from the `main-firmware` wiki page under
//! "Fault log".

use aphid_can::{Bms, BmsReason, Fault, FaultCode, FaultRecord};
use ecu_core::{Distance, Duration, Speed};
use embedded_storage::Storage;
use parameters::{Answer, LogWord, Refusal};

const CRC: crc::Crc<u32, crc::NoTable> = crc::Crc::<u32, crc::NoTable>::new(&crc::CRC_32_ISO_HDLC);

/// A fault that has latched, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NewFault {
    pub fault: Fault,
    /// The BMS that gave a reason for it. When both did, each has an entry.
    pub bms: Option<(Bms, BmsReason)>,
    pub since_wake: Duration,
}

/// The last [`FaultLog::CAPACITY`] faults. The entry with number `n` has the
/// place `n` modulo that, so a new one replaces the oldest.
///
/// An entry is the words of a [`FaultRecord`] and a CRC-32 over them, all
/// big-endian. A power loss during a write damages only that entry.
#[derive(Debug)]
pub struct FaultLog {
    address: u32,
    /// The number of the last entry, 0 for an empty log. `None` when the FRAM
    /// did not answer at start. Nothing is stored then, because a wrong number
    /// would replace other entries.
    newest: Option<u32>,
    /// The number of the wake in the last entry.
    last_wake: u32,
}

impl FaultLog {
    pub const CAPACITY: u8 = 128;
    /// The bytes it takes in the memory.
    pub const LEN: u32 = Self::CAPACITY as u32 * Self::SPACE;
    /// The bytes for one entry, with room for more words.
    const SPACE: u32 = 32;
    const ENTRY: usize = 4 * FaultRecord::WORDS + 4;

    /// Finds the last entry in the log at `address`, which must stay the same
    /// in every version of the firmware. Damaged entries are skipped.
    pub fn load<M: Storage>(memory: &mut M, address: u32) -> Self {
        let mut log = Self {
            address,
            newest: None,
            last_wake: 0,
        };
        let mut newest = 0;
        for place in 0..Self::CAPACITY {
            let Ok(record) = log.read(memory, place) else {
                return log;
            };
            if let Some(record) = record.filter(|record| record.number > newest) {
                newest = record.number;
                log.last_wake = record.wake;
            }
        }
        log.newest = Some(newest);
        log
    }

    /// The number of the wake in the last entry, 0 without one.
    pub const fn last_wake(&self) -> u32 {
        self.last_wake
    }

    /// Stores `new` as the last entry. When the FRAM does not take it, the entry
    /// is lost.
    pub fn append<M: Storage>(
        &mut self,
        memory: &mut M,
        new: &NewFault,
        wake: u32,
        speed: Option<Speed>,
        odometer: Option<Distance>,
    ) {
        let Some(number) = self.newest.and_then(|newest| newest.checked_add(1)) else {
            return;
        };
        let record = FaultRecord {
            number,
            code: FaultCode::Known(new.fault),
            bms: new.bms,
            speed,
            wake,
            since_wake: new.since_wake,
            odometer,
        };
        // The remainder is below the capacity, so it fits.
        let place = u8::try_from(number % u32::from(Self::CAPACITY)).unwrap_or(0);
        if memory
            .write(self.address_of(place), &Self::encode(&record))
            .is_ok()
        {
            self.newest = Some(number);
        }
    }

    /// Answers [`Request::LogInfo`](parameters::Request::LogInfo).
    pub fn info(&self) -> Result<Answer, Refusal> {
        Ok(Answer::LogInfo {
            capacity: Self::CAPACITY.into(),
            newest: self.newest.ok_or(Refusal::NotKnown)?,
        })
    }

    /// Answers [`Request::ReadLog`](parameters::Request::ReadLog).
    pub fn word<M: Storage>(&self, memory: &mut M, word: LogWord) -> Result<Answer, Refusal> {
        let index = usize::from(word.word);
        if word.place >= Self::CAPACITY || index >= FaultRecord::WORDS {
            return Err(Refusal::OutOfBounds);
        }
        let record = self.read(memory, word.place).ok().flatten();
        let words = record.ok_or(Refusal::NotKnown)?.to_words();
        let bits = *words.get(index).ok_or(Refusal::OutOfBounds)?;
        Ok(Answer::LogWord { word, bits })
    }

    /// Answers [`Request::ClearLog`](parameters::Request::ClearLog). It writes
    /// zeros over every entry.
    pub fn clear<M: Storage>(&mut self, memory: &mut M) -> Result<Answer, Refusal> {
        const BLOCK: usize = 256;
        const { assert!((FaultLog::LEN as usize).is_multiple_of(BLOCK)) }
        for offset in (0..Self::LEN).step_by(BLOCK) {
            memory
                .write(self.address + offset, &[0; BLOCK])
                .map_err(|_| Refusal::NotStored)?;
        }
        self.newest = Some(0);
        Ok(Answer::LogCleared)
    }

    const fn address_of(&self, place: u8) -> u32 {
        self.address + place as u32 * Self::SPACE
    }

    /// The entry at `place`, or `None` when it is empty or damaged.
    fn read<M: Storage>(&self, memory: &mut M, place: u8) -> Result<Option<FaultRecord>, M::Error> {
        let mut bytes = [0; Self::ENTRY];
        memory.read(self.address_of(place), &mut bytes)?;
        Ok(Self::decode(&bytes))
    }

    fn encode(record: &FaultRecord) -> [u8; Self::ENTRY] {
        let mut bytes = [0; Self::ENTRY];
        let (chunks, _) = bytes.as_chunks_mut();
        let mut digest = CRC.digest();
        let words = record.to_words().map(u32::to_be_bytes);
        words.iter().for_each(|word| digest.update(word));
        let crc = digest.finalize().to_be_bytes();
        for (chunk, word) in chunks.iter_mut().zip(words.iter().chain([&crc])) {
            *chunk = *word;
        }
        bytes
    }

    fn decode(bytes: &[u8; Self::ENTRY]) -> Option<FaultRecord> {
        let (content, crc) = bytes.split_last_chunk()?;
        if CRC.checksum(content) != u32::from_be_bytes(*crc) {
            return None;
        }
        let (words, _) = content.as_chunks();
        let words: &[[u8; 4]; FaultRecord::WORDS] = words.try_into().ok()?;
        FaultRecord::from_words(words.map(u32::from_be_bytes))
    }
}
