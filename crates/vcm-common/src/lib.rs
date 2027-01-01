//! What the VCM's main and supervisor MCUs share, tested on the host: the
//! serial link between them, the accelerator's dividers and fixed limits,
//! the limits on the torque request, the dividers of the 12 V supplies, and the current sense of the high-side
//! switches.
//!
//! The serial link is a wire format between the two MCUs: a change to it
//! means flashing both.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// The link and the limits are used on both MCUs' safety paths, which must
// not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod accelerator;
pub mod high_side;
pub mod link;
pub mod power;
pub mod torque;
