//! Drivers for the chips around the MCU of an ECU, one module per chip.
//!
//! A driver reaches its chip through the `embedded-hal` traits, so its tests run
//! on the host against a fake chip. It decides nothing about the car: what a
//! reading means for the car is in the application crates.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// This runs beside the step functions, which must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod fram;
