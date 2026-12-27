//! Draws the driver display into an RGB565 frame.
//!
//! The graphics are SVG files in `assets/`, rasterized when the crate is
//! built, so the MCU only copies and blends pixels. There is one set of
//! [`Assets`] for each screen size. A binary that names only one of them
//! does not carry the others.
//!
//! A [`Picture`] is one frame buffer. It draws a view of `display-control`
//! and touches only the pixels that the needle covered or will cover.
//! [`Refreshes`] counts whether the drawing keeps up with the screen. A
//! [`TestPattern`] checks a new panel instead.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// Drawing must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod assets;
mod color;
mod pattern;
mod picture;
mod refreshes;
mod rotation;

pub use assets::Assets;
pub use color::Rgb565;
pub use pattern::TestPattern;
pub use picture::Picture;
pub use refreshes::{Refreshes, Summary};
