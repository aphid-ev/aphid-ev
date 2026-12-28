//! The application of the driver display, tested on the host.
//!
//! One [`Display`] holds the application's state and implements
//! [`ecu_core::Application`]. Each step takes the CAN2 messages received
//! since the last one and the state of the turn signal lamp, and returns what to show and the odometer reading to
//! store with an [`OdometerStore`]. It draws nothing: that is the
//! `display-ui` crate. The `display` wiki page says what is shown when.
//!
//! [`demo`] makes messages for a display without a CAN bus.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// The step function must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod demo;
mod display;
mod inputs;
mod needle;
mod odometer;
mod outputs;

pub use display::{Display, ENERGY_STATUS_TIMEOUT, VEHICLE_STATUS_TIMEOUT};
pub use inputs::Inputs;
pub use needle::NeedleSpeed;
pub use odometer::{Distance, OdometerStore};
pub use outputs::{Charging, Driving, Outputs, View};
