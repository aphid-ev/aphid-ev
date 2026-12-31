//! VCM firmware for the main MCU, STM32G491RE.
//!
//! It runs [`Vcm`] every 10 ms on the board that [`board`] describes.
//! Behaviour belongs in `vcm-control`, `vcm-common`, `can2` and `ev-can`; this
//! binary only connects their logic to the peripherals.

#![no_std]
#![no_main]

mod board;
mod messages;

use board::{AnalogPins, Board, Controls, SwitchPins};
use defmt::{info, unwrap};
use ecu_common::{Clock, Io, StepLoop};
use ecu_core::Instant;
use embassy_executor::Spawner;
use messages::{RECEIVED, TO_BMS, TO_DISPLAY, TO_EV_CAN, TO_MONITOR};
use vcm_common::high_side::{Channels, Load};
use vcm_common::link::MainState;
use vcm_control::{Config, Inputs, Outputs, Vcm};
use {defmt_rtt as _, panic_probe as _};

/// The pins and messages, as the step loop uses them.
struct MainIo {
    controls: Controls,
    switches: SwitchPins,
    analog: AnalogPins,
    /// The defaults, until the parameters are read from the FRAM.
    config: Config,
    /// What was last logged.
    state: MainState,
    overloaded: Channels<bool>,
}

impl MainIo {
    fn log(&mut self, outputs: &Outputs) {
        if outputs.monitor.state != self.state {
            self.state = outputs.monitor.state;
            info!("State: {}", self.state);
        }
        let loads = &outputs.high_side_loads;
        let overloaded = Channels {
            out0: loads.out0 == Load::Overload,
            out1: loads.out1 == Load::Overload,
            out2: loads.out2 == Load::Overload,
            out3: loads.out3 == Load::Overload,
        };
        if overloaded != self.overloaded {
            self.overloaded = overloaded;
            info!(
                "Overloaded: STOP {}, REVERSE {}, EV CTRL {}, FAN CTRL {}",
                overloaded.out0, overloaded.out1, overloaded.out2, overloaded.out3
            );
        }
    }
}

impl Io<Vcm> for MainIo {
    fn inputs(&mut self, _now: Instant) -> Inputs {
        Inputs {
            switches: self.switches.read(),
            analog: self.analog.sample(),
            received: RECEIVED.take(),
        }
    }

    fn config(&self) -> &Config {
        &self.config
    }

    fn apply(&mut self, outputs: Outputs) {
        self.controls.apply(&outputs.pins, outputs.high_side_select);
        TO_EV_CAN.signal(outputs.ev_can);
        if let Some(status) = outputs.fault_status {
            TO_DISPLAY.signal(status);
        }
        TO_BMS.signal(outputs.contactors);
        TO_MONITOR.signal(outputs.monitor);
        self.log(&outputs);
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let board = Board::new(embassy_stm32::init(Clock::config()));

    info!("VCM main MCU started");

    spawner.spawn(unwrap!(messages::receive_ev_can(board.from_ev_can)));
    spawner.spawn(unwrap!(messages::receive_can2(board.from_can2)));
    spawner.spawn(unwrap!(messages::receive_monitor(board.from_monitor)));
    spawner.spawn(unwrap!(messages::send_ev_can(board.to_ev_can)));
    spawner.spawn(unwrap!(messages::send_can2(board.to_can2)));
    spawner.spawn(unwrap!(messages::send_monitor(board.to_monitor)));

    let io = MainIo {
        controls: board.controls,
        switches: board.switches,
        analog: board.analog,
        config: Config::default(),
        state: MainState::Off,
        overloaded: Channels::default(),
    };
    // No other task is guarded, see `messages`.
    StepLoop::new(board.watchdog, Vcm::new(Clock::now()), io, [])
        .run()
        .await
}
