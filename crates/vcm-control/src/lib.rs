//! The application of the VCM's main MCU, tested on the host.
//!
//! Safety-relevant: the direction rules live here. Change them only with a
//! test that covers the change.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

pub mod direction;
