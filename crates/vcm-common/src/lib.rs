//! What the VCM's main and monitor MCUs share, tested on the host.
//!
//! The serial link is a wire format between the two MCUs: a change to it
//! means flashing both.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

pub mod link;
