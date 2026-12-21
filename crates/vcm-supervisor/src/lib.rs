//! The application of the VCM's monitor MCU, tested on the host.
//!
//! One [`Supervisor`] holds the application's state and implements
//! [`ecu_core::Application`]. The binary calls its
//! [`step`](ecu_core::Application::step) every 10 ms with the inputs it
//! gathered, and applies the outputs it returns. The `firmware` wiki page
//! describes the structure.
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
mod supervisor;

pub use supervisor::{Inputs, Outputs, Supervisor, blames_main};
