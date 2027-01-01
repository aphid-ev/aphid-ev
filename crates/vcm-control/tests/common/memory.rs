//! The FRAM of the VCM.
#![allow(dead_code)]

use embedded_storage::{ReadStorage, Storage};
use parameters::SemVer;

pub const VERSION: SemVer = SemVer {
    major: 1,
    minor: 0,
    patch: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryError;

#[derive(Debug, Clone)]
pub struct Memory {
    pub bytes: Vec<u8>,
    /// Bytes that can still be written before the power fails.
    pub power: Option<usize>,
    /// Whether the chip answers.
    pub connected: bool,
}

impl Memory {
    pub fn filled(byte: u8) -> Self {
        Self {
            bytes: vec![byte; 2_048],
            power: None,
            connected: true,
        }
    }

    /// Replaces everything by one copy of these IDs and values, in the format
    /// on the `parameters` wiki page.
    pub fn save(&mut self, values: &[(u16, u32)]) {
        let mut copy = 1u32.to_be_bytes().to_vec();
        copy.extend(u16::try_from(values.len()).unwrap().to_be_bytes());
        for (id, value) in values {
            copy.extend(id.to_be_bytes());
            copy.extend(value.to_be_bytes());
        }
        copy.extend(crc32(&copy).to_be_bytes());
        self.bytes.fill(0);
        self.bytes[..copy.len()].copy_from_slice(&copy);
    }
}

/// The CRC-32 of zlib.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}

impl ReadStorage for Memory {
    type Error = MemoryError;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), MemoryError> {
        if !self.connected || self.power == Some(0) {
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
        for (address, byte) in (offset as usize..).zip(bytes) {
            if !self.connected || self.power == Some(0) {
                return Err(MemoryError);
            }
            if let Some(power) = &mut self.power {
                *power -= 1;
            }
            self.bytes[address] = *byte;
        }
        Ok(())
    }
}
