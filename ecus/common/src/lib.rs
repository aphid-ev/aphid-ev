//! Setup code that is the same in the firmware of every ECU with an STM32G4:
//! the clocks, the CAN controller, the mailbox for received messages, and the
//! loop that steps the application and feeds the watchdog.
//!
//! Nothing here can be tested on the host, so keep it to setup. Behaviour
//! belongs in a crate under `crates/`. The binary names the pins and selects
//! the chip, through the features of `embassy-stm32`.

#![no_std]

mod can;
mod clock;
mod mailbox;
mod step_loop;

pub use can::BusMode;
pub use clock::Clock;
pub use mailbox::Mailbox;
pub use step_loop::{Io, StepLoop, WATCHDOG_TIMEOUT};
