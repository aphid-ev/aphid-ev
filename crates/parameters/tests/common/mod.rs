//! What the tests share: a table, and a memory that can fail.
#![allow(dead_code)]

use embedded_storage::{ReadStorage, Storage};
use parameters::{Access, Parameter, ParameterId, Persistence, Range, SemVer, Store, Table};

pub const VERSION: SemVer = SemVer {
    major: 1,
    minor: 4,
    patch: 2,
};

pub const PEDAL: ParameterId = ParameterId::new(1);
pub const TEMPERATURE: ParameterId = ParameterId::new(2);
pub const FAN: ParameterId = ParameterId::new(5);
pub const ODOMETER: ParameterId = ParameterId::new(9);

pub const PEDAL_ROW: Parameter = Parameter {
    id: PEDAL,
    name: "Pedal released",
    unit: "mV",
    range: Range::U32 {
        default: 500,
        min: 0,
        max: 5_000,
    },
    access: Access::SafeState,
    persistence: Persistence::Saved,
};
pub const TEMPERATURE_ROW: Parameter = Parameter {
    id: TEMPERATURE,
    name: "Lowest temperature",
    unit: "0.1 °C",
    range: Range::I32 {
        default: -50,
        min: -400,
        max: 850,
    },
    access: Access::Always,
    persistence: Persistence::Saved,
};
pub const FAN_ROW: Parameter = Parameter {
    id: FAN,
    name: "Fan",
    unit: "",
    range: Range::Bool { default: true },
    access: Access::Always,
    persistence: Persistence::Saved,
};
pub const ODOMETER_ROW: Parameter = Parameter {
    id: ODOMETER,
    name: "Odometer",
    unit: "km",
    range: Range::U32 {
        default: 0,
        min: 0,
        max: 999_999,
    },
    access: Access::SafeState,
    persistence: Persistence::Live,
};

pub static TABLE: Table<4> = Table::new([PEDAL_ROW, TEMPERATURE_ROW, FAN_ROW, ODOMETER_ROW]);

/// The fingerprint of [`TABLE`].
pub const FINGERPRINT: u32 = 0x13e6_d738;
/// The first save of the defaults of [`TABLE`].
pub const COPY_BYTES: [u8; 28] = [
    0x00, 0x00, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01, 0x00, 0x00, 0x01, 0xf4, 0x00, 0x02, 0xff, 0xff,
    0xff, 0xce, 0x00, 0x05, 0x00, 0x00, 0x00, 0x01, 0xaa, 0x29, 0xe9, 0x6f,
];

pub const COPY: usize = 64;
/// The copies are not at the start, to catch an address that is.
pub const ADDRESS: u32 = 16;
pub const STORE: Store<COPY> = Store::new(ADDRESS);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryError;

/// An FRAM that keeps the bytes written before the power fails.
#[derive(Debug, Clone)]
pub struct Memory {
    pub bytes: Vec<u8>,
    /// Bytes that can still be written before the power fails.
    pub power: Option<usize>,
    /// Whether the chip answers.
    pub connected: bool,
    /// An address where a written byte does not stick.
    pub stuck: Option<usize>,
}

impl Memory {
    pub fn filled(byte: u8) -> Self {
        Self {
            bytes: vec![byte; ADDRESS as usize + 2 * COPY],
            power: None,
            connected: true,
            stuck: None,
        }
    }

    pub fn blank() -> Self {
        Self::filled(0)
    }

    pub fn copy(&self, index: usize) -> &[u8] {
        let start = ADDRESS as usize + index * COPY;
        &self.bytes[start..start + COPY]
    }

    pub fn flip(&mut self, copy: usize, offset: usize) {
        self.bytes[ADDRESS as usize + copy * COPY + offset] ^= 1;
    }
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
            if self.stuck != Some(address) {
                self.bytes[address] = *byte;
            }
        }
        Ok(())
    }
}
