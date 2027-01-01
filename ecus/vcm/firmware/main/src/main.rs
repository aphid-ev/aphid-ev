//! VCM firmware for the main MCU, STM32G491RE.
//!
//! It runs [`Vcm`] every 10 ms on the board that [`board`] describes.
//! Behaviour belongs in `vcm-control`, `vcm-common`, `aphid-can` and `ev-can`; this
//! binary only connects their logic to the peripherals.

#![no_std]
#![no_main]

mod board;
mod gateway;
mod messages;

use board::{AnalogPins, Board, Controls, Fram, SwitchPins};
use boot_protocol::EcuType;
use cortex_m::peripheral::SCB;
use defmt::{info, unwrap, warn};
use ecu_common::{Clock, Io, StepLoop};
use ecu_core::Instant;
use embassy_executor::Spawner;
use gateway::FORWARDER;
use messages::{ANSWER, RECEIVED, REQUEST, STATUS, TO_BMS, TO_EV_CAN, TO_SUPERVISOR};
use vcm_common::high_side::{Channels, Load};
use vcm_common::link::MainState;
use vcm_control::{Config, Inputs, Outputs, Settings, Vcm};
use {defmt_rtt as _, panic_probe as _};

// The header that the bootloader checks before it starts this image. memory.x
// reserves its place.
boot_protocol::image_header!(Some(EcuType::VcmMain));

/// The pins and messages, as the step loop uses them.
struct MainIo {
    controls: Controls,
    switches: SwitchPins,
    analog: AnalogPins,
    fram: Fram,
    settings: Settings,
    /// What the last step returned.
    last: Outputs,
    /// What was last logged.
    state: MainState,
    overloaded: Channels<bool>,
}

impl MainIo {
    fn log(&mut self, outputs: &Outputs) {
        if outputs.supervisor.state != self.state {
            self.state = outputs.supervisor.state;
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
        let mut inputs = Inputs {
            switches: self.switches.read(),
            analog: self.analog.sample(),
            received: RECEIVED.take(),
            new_odometer: None,
        };
        // Between two steps, which all use one set of parameters. The longest
        // request clears the log. It moves about 4.3 KB on SPI, which takes 2 ms.
        if let Some((node, request)) = REQUEST.try_take()
            && let Some(answer) =
                self.settings
                    .answer_from(node, request, &mut inputs, &self.last, &mut self.fram)
        {
            ANSWER.signal((node, answer));
        }
        inputs
    }

    fn config(&self) -> &Config {
        self.settings.config()
    }

    fn apply(&mut self, outputs: Outputs) {
        self.controls.apply(&outputs.pins, outputs.high_side_select);
        // Before the command that could close a contactor.
        FORWARDER.set(outputs.gateway);
        TO_EV_CAN.signal(outputs.ev_can);
        if let Some(status) = outputs.status {
            STATUS.signal(status);
        }
        TO_BMS.signal(outputs.contactors);
        TO_SUPERVISOR.signal(outputs.supervisor);
        // At most the odometer and one fault, after everything that is urgent.
        // An FRAM that does not answer takes no longer.
        self.settings.store(&outputs, &mut self.fram);
        self.log(&outputs);
        if outputs.reset {
            info!("Resetting into the bootloader");
            SCB::sys_reset();
        }
        self.last = outputs;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut board = Board::new(embassy_stm32::init(Clock::config()));

    info!("VCM main MCU started");

    spawner.spawn(unwrap!(messages::receive_ev_can(board.from_ev_can)));
    spawner.spawn(unwrap!(messages::receive_aphid_can(board.from_aphid_can)));
    spawner.spawn(unwrap!(messages::receive_supervisor(board.from_supervisor)));
    spawner.spawn(unwrap!(messages::send_ev_can(board.to_ev_can)));
    spawner.spawn(unwrap!(messages::send_aphid_can(board.to_aphid_can)));
    spawner.spawn(unwrap!(messages::send_supervisor(board.to_supervisor)));

    let settings = Settings::load(&mut board.fram, boot_protocol::package_version!());
    let faults = settings.faults();
    let odometer = settings.odometer();
    if !faults.is_empty() {
        warn!("The parameters could not be loaded");
    }

    let io = MainIo {
        controls: board.controls,
        switches: board.switches,
        analog: board.analog,
        fram: board.fram,
        settings,
        last: Outputs::default(),
        state: MainState::Off,
        overloaded: Channels::default(),
    };
    // No other task is guarded, see `messages`.
    let vcm = Vcm::new(Clock::now())
        .with_faults(faults)
        .with_odometer(odometer);
    StepLoop::new(board.watchdog, vcm, io, []).run().await
}
