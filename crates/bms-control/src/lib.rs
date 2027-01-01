//! The application of the BMS controllers, tested on the host.
//!
//! One [`BmsController`] holds the application's state and implements
//! [`ecu_core::Application`]. Both controllers run the same code, and
//! [`aphid_can::Bms`] says which pack it is. The binary calls its
//! [`step`](ecu_core::Application::step) every 10 ms with the inputs it
//! gathered, and applies the outputs it returns. The `firmware` wiki page
//! describes the structure, and the `bms` page the behaviour.
//!
//! So far it follows the contactor commands, corrects the string current,
//! counts the charge out of the battery and tracks the age of every
//! measurement. It also checks the pack voltages and the auxiliary contacts,
//! calculates the current limits, and opens the contactors when a cell or the
//! current is outside its limits. A filter for each cell estimates the state of
//! charge, and the cells are balanced to the voltage that the VCM sends. For an
//! update it resets into its bootloader, unless an output to a contactor is on.
//! It goes to sleep when nothing on Aphid-CAN keeps it awake.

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

pub mod amplifiers;
pub mod auxiliary;
pub mod balancing;
pub mod cell_messages;
pub mod charge;
pub mod config;
pub mod contactors;
mod controller;
pub mod current;
pub mod inputs;
pub mod limits;
pub mod measurements;
pub mod outputs;
pub mod protection;
pub mod state_of_charge;
pub mod storage;
pub mod voltages;

pub use config::Config;
pub use controller::BmsController;
pub use inputs::Inputs;
pub use measurements::Measurements;
pub use outputs::Outputs;
