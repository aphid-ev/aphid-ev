//! Core of the manager: everything its window and its command line do on the
//! bus, without drawing or printing. It also has a simulated car, for
//! the tests and for trying the manager without hardware.

pub mod bus;
pub mod client;
pub mod monitor;
pub mod replay;
pub mod scan;
pub mod session;
pub mod simulation;
pub mod table;
pub mod update;
pub mod usb;
