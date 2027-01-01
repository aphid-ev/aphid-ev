//! The main application in a simulated car, with the real supervisor and the real
//! contactor rules of the BMS.

#[allow(clippy::module_inception)]
mod car;
#[path = "../common/mod.rs"]
mod common;
mod contactors;
mod drive;
mod fault_log;
mod faults;
mod live;
mod odometer;
mod pins;
mod properties;
mod service;
mod shutdown;
mod tuning;
