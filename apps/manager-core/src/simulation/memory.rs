//! The memory in which a simulated ECU keeps its parameters.

use std::convert::Infallible;

use embedded_storage::{ReadStorage, Storage};

/// An FRAM with the size of the one in the VCM. It keeps its bytes without
/// power.
pub struct Memory(Vec<u8>);

impl Memory {
    /// A new chip, in which nothing has been saved.
    pub fn new() -> Self {
        Self(vec![0; vcm_control::storage::CAPACITY as usize])
    }
}

impl ReadStorage for Memory {
    type Error = Infallible;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Infallible> {
        let start = offset as usize;
        bytes.copy_from_slice(&self.0[start..start + bytes.len()]);
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.0.len()
    }
}

impl Storage for Memory {
    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Infallible> {
        let start = offset as usize;
        self.0[start..start + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}
