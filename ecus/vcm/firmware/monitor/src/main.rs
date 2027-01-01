//! VCM firmware for the supervisor MCU, STM32G431CB.
//!
//! It runs [`Supervisor`] every 10 ms on the board that [`board`] describes.
//! Behaviour belongs in `vcm-supervision`, `vcm-common` and `ev-can`; this
//! binary only connects their logic to the peripherals.

#![no_std]
#![no_main]

mod board;
mod messages;

use board::{Analog, Board, Controls, Switches};
use boot_protocol::EcuType;
use cortex_m::peripheral::SCB;
use defmt::{info, unwrap};
use ecu_common::{Clock, Io, StepLoop};
use ecu_core::Instant;
use embassy_executor::Spawner;
use messages::{RECEIVED, TO_MAIN};
use vcm_common::high_side::Load;
use vcm_common::link::SupervisorState;
use vcm_supervision::{Inputs, Outputs, Supervisor};
use {defmt_rtt as _, panic_probe as _};

// The header that the bootloader checks before it starts this image. memory.x
// reserves its place.
boot_protocol::image_header!(Some(EcuType::VcmSupervisor));

/// The pins and messages, as the step loop uses them.
struct SupervisorIo {
    controls: Controls,
    switches: Switches,
    analog: Analog,
    /// What was last logged.
    state: SupervisorState,
    overloaded: bool,
}

impl SupervisorIo {
    fn log(&mut self, outputs: &Outputs) {
        if outputs.main.state != self.state {
            self.state = outputs.main.state;
            info!("State: {}", self.state);
        }
        let overloaded = outputs.safe_power_load == Load::Overload;
        if overloaded != self.overloaded {
            self.overloaded = overloaded;
            info!("SAFE PWR load: {}", outputs.safe_power_load);
        }
    }
}

impl Io<Supervisor> for SupervisorIo {
    fn inputs(&mut self, _now: Instant) -> Inputs {
        let samples = self.analog.sample();
        Inputs {
            interlock: self.switches.interlock.is_high(),
            brake1: self.switches.brake1.is_high(),
            brake2: self.switches.brake2.is_high(),
            pedal_home: self.switches.pedal_home.is_low(),
            accelerator: samples.accelerator,
            high_side_sense: samples.high_side_sense,
            ..RECEIVED.take()
        }
    }

    fn config(&self) -> &() {
        &()
    }

    fn apply(&mut self, outputs: Outputs) {
        self.controls.apply(&outputs);
        TO_MAIN.signal(outputs.main);
        self.log(&outputs);
        if outputs.reset {
            info!("Resetting into the bootloader");
            SCB::sys_reset();
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let board = Board::new(embassy_stm32::init(Clock::config()));

    info!("VCM supervisor MCU started");

    spawner.spawn(unwrap!(messages::receive_ev_can(board.ev_can)));
    spawner.spawn(unwrap!(messages::receive_main(board.from_main)));
    spawner.spawn(unwrap!(messages::send_main(board.to_main)));

    let io = SupervisorIo {
        controls: board.controls,
        switches: board.switches,
        analog: board.analog,
        state: SupervisorState::Init,
        overloaded: false,
    };
    // No other task is guarded, see `messages`.
    let supervisor = Supervisor::new(Clock::now()).with_firmware(boot_protocol::package_version!());
    StepLoop::new(board.watchdog, supervisor, io, [])
        .run()
        .await
}
