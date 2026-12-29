//! A simulated battery that runs the application of both BMS controllers.
//!
//! The simulation knows the true state of every cell, so a test can compare
//! it with what the controllers report. [`Simulation`] ties the parts
//! together, and [`Scenario`] says how a run starts and what goes wrong in it.
//! The `firmware` wiki page describes it.
//!
//! Physical values are `f64` in SI units, with temperatures in °C. A current
//! is positive out of the battery, as in the firmware. No value of the cell
//! model has been measured on a Zoe module.

pub mod bus;
pub mod cell;
pub mod controller;
pub mod errors;
pub mod load;
pub mod pack;
pub mod random;
pub mod report;
pub mod simulation;
pub mod vcm;

pub use controller::Controller;
pub use errors::{ChannelError, Errors, Fault, TimedFault};
pub use load::{Limits, Profile};
pub use pack::{Pack, Spread};
pub use report::Report;
pub use simulation::{Scenario, Simulation};
