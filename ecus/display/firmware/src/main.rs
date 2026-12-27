//! Driver display firmware, STM32U5G9.
//!
//! A starting point only: it brings up embassy on the default clocks and
//! logs a heartbeat. It drives no pins, so it runs on any board. Behaviour
//! belongs in a crate under `crates/`; this binary will wire its logic to
//! the panel, CAN2 and the odometer memory.

#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

// Linked so every firmware build checks that the shared crate compiles for
// this target. Drop this once the application runs.
use display_control as _;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let _peripherals = embassy_stm32::init(Default::default());

    info!("display started");

    loop {
        Timer::after_secs(1).await;
        info!("alive");
    }
}
