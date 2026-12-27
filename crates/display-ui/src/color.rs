//! The pixel format of the frame.

use bytemuck::{Pod, Zeroable};

/// A colour with 5 bits of red, 6 of green and 5 of blue, as the LTDC reads
/// it from memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(transparent)]
pub struct Rgb565(u16);

impl Rgb565 {
    pub const BLACK: Self = Self(0);

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    pub const fn to_bits(self) -> u16 {
        self.0
    }
}
