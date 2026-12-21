//! The application of the VCM's monitor MCU, tested on the host.
//!
//! Safety-relevant: the accelerator check and the checks on the main MCU
//! live here. Change them only with a test that covers the change.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// The monitor's checks must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod accelerator;
pub mod monitor;
