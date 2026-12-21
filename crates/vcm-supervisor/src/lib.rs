//! The application of the VCM's monitor MCU, tested on the host.
//!
//! Safety-relevant: throttle plausibility and the checks on the main MCU
//! live here. Change them only with a test that covers the change.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

pub mod monitor;
pub mod throttle;
