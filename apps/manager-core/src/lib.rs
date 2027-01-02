//! Core of the manager: everything its window and its command line do on the
//! bus, without drawing or printing. Testable against a fake bus without
//! hardware.

pub mod bus;
pub mod session;
pub mod update;
pub mod usb;

#[cfg(test)]
mod fake;
