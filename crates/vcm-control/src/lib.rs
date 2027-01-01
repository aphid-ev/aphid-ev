//! The application of the VCM's main MCU, tested on the host.
//!
//! One [`Vcm`] holds the application's state and implements
//! [`ecu_core::Application`]. The binary calls its
//! [`step`](ecu_core::Application::step) every 10 ms with the inputs it
//! gathered, and applies the outputs it returns. The `firmware` wiki page
//! describes the structure.
//!
//! Safety-relevant: the contactor sequence, the fault reactions, the
//! heartbeat timeouts, the pedal position, the brake state, the direction
//! rules, the vehicle states, the torque request, the shutdown before a reset, the
//! service mode with its gateway and the writes to parameters live here. Change them only with a test that covers the change.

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

pub mod config;
pub mod contactors;
pub mod direction;
pub mod driver;
pub mod fault;
pub mod fault_log;
pub mod inputs;
pub mod odometer;
pub mod outputs;
pub mod proximity;
mod report;
pub mod service;
pub mod settings;
pub mod shutdown;
pub mod speed;
mod status;
pub mod stop_lamps;
pub mod storage;
pub mod torque;
mod vcm;
pub mod vehicle;

pub use config::Config;
pub use fault::{Fault, Faults, Reaction};
pub use inputs::Inputs;
pub use outputs::Outputs;
pub use settings::Settings;
pub use vcm::{BMS_FIRST_STATUS, HEARTBEAT_TIMEOUT, SUPERVISOR_FIRST_MESSAGE, Vcm};
