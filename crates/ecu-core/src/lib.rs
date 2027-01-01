//! The pieces every ECU's logic needs: units over integers, the scaling of
//! ADC readings, time in
//! milliseconds, debounce, timeout and low-pass filters, received values that are
//! used only while recent, a heartbeat that tracks another unit's messages,
//! the sleep rule of the nodes on Aphid-CAN, the latched fault set, the bounds of
//! a parameter, the tasks the watchdog guards, and the [`Application`] trait
//! every ECU's application implements.
//!
//! The crate reads no clock. Everything that depends on time takes `now`
//! as an argument, so a test sets the time.
//!
//! The types have arithmetic operators, and none of them panics: time wraps
//! like a clock, and quantities saturate at the limits of their type.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// The step functions built on this crate must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod adc;
pub mod application;
pub mod bounds;
pub mod fault;
pub mod filter;
pub mod fresh;
pub mod heartbeat;
pub mod sleep;
pub mod time;
pub mod units;
pub mod vital;

pub use adc::AdcReference;
pub use application::Application;
pub use bounds::{Bounds, OutOfBounds};
pub use fault::{Fault, FaultSet};
pub use filter::{Debounce, LowPass, Timeout};
pub use fresh::Fresh;
pub use heartbeat::{Heartbeat, HeartbeatStatus};
pub use sleep::{SleepRule, SleepStatus};
pub use time::{Duration, Instant};
pub use units::{
    Acceleration, Distance, Fraction, Microvolts, Milliamperes, Millimetres, MillinewtonMetres,
    Millivolts, Power, Ratio, Speed,
};
pub use vital::{Vital, Vitals};
