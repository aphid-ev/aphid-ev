//! Draws the driver display into an RGB565 frame.
//!
//! The graphics are SVG files in `assets/`, rasterized when the crate is
//! built, so the MCU only copies and blends pixels. There is one set of
//! [`Assets`] for each screen size. A binary that names only one of them
//! does not carry the others.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

pub mod assets;
mod color;

pub use assets::Assets;
pub use color::Rgb565;
