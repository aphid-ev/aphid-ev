//! VCM firmware for the main MCU, STM32G491RE.
//!
//! A starting point only: it runs the application, but no inputs or outputs
//! are connected to it yet. It drives no pins, so it runs on any board
//! revision, but the board needs the 16 MHz crystal.
//! Behaviour belongs in `vcm-control`, `vcm-common` and `ev-can`; this
//! binary will wire their logic to the peripherals.

#![no_std]
#![no_main]

use defmt::info;
use ecu_common::{Clock, Io, StepLoop};
use ecu_core::Instant;
use embassy_executor::Spawner;
use vcm_control::{Config, Inputs, Outputs, Vcm};
use {defmt_rtt as _, panic_probe as _};

// Linked so every firmware build checks that the shared crates compile for
// this target. Drop these once the logic is wired in.
use {ev_can as _, vcm_common as _};

/// Stands in for the board until its pins are wired: the application sees
/// inputs that are all off and no messages, and its outputs go nowhere.
struct Unwired {
    config: Config,
}

impl Io<Vcm> for Unwired {
    fn inputs(&mut self, _now: Instant) -> Inputs {
        Inputs::default()
    }

    fn config(&self) -> &Config {
        &self.config
    }

    fn apply(&mut self, _outputs: Outputs) {}
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let peripherals = embassy_stm32::init(Clock::config());

    info!("VCM main MCU started");

    let application = Vcm::new(Clock::now());
    let io = Unwired {
        config: Config::default(),
    };
    // No other task has to run yet.
    StepLoop::new(peripherals.IWDG, application, io, [])
        .run()
        .await
}
