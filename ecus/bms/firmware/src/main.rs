//! BMS firmware for the master board of both packs, STM32G491RE.
//!
//! It runs [`BmsController`] every 10 ms on the board that [`board`] describes.
//! Behaviour belongs in `bms-control` and `aphid-can`. This binary only connects
//! their logic to the peripherals.
//!
//! It has no driver for the cell boards yet, task `2h7v.ur`. The application
//! never gets a cell voltage, so it stays blocked and closes no contactor. It
//! runs on the default parameters until `2h7v.q4`.

#![no_std]
#![no_main]

mod board;
mod measure;
mod messages;

use aphid_can::{Bms, BmsState};
use bms_control::inputs::{BOARDS, BoardReading, Stored};
use bms_control::storage::{ChargeStore, LeadStore};
use bms_control::{BmsController, Config, Inputs, Outputs};
use board::{AnalogPins, Board, ContactorPins, Fram, Transceiver};
use boot_protocol::EcuType;
use cortex_m::peripheral::SCB;
use defmt::{Debug2Format, info, unwrap, warn};
use ecu_common::{Clock, Io, StepLoop};
use ecu_core::{Instant, SleepStatus};
use embassy_executor::Spawner;
use measure::{CONTACTS, CURRENTS, READ_CONTACTS};
use messages::{Messages, RECEIVED, TO_SEND};
use {defmt_rtt as _, panic_probe as _};

// The header that the bootloader checks before it starts this image. memory.x
// reserves its place.
boot_protocol::image_header!(Some(EcuType::Bms));

/// What the BMS keeps in its FRAM.
struct Memory {
    fram: Fram,
    lead: LeadStore,
    charge: ChargeStore,
    /// The last write failed. Logged once.
    failed: bool,
}

impl Memory {
    const fn new(fram: Fram) -> Self {
        Self {
            fram,
            lead: LeadStore::new(),
            charge: ChargeStore::new(),
            failed: false,
        }
    }

    fn load(&mut self) -> Stored {
        Stored {
            output_lead: self.lead.load(&mut self.fram),
            charge: self.charge.load(&mut self.fram),
        }
    }

    /// Writes what has changed. The charge takes a few milliseconds, once a
    /// second. An FRAM that does not answer takes no longer.
    fn save(&mut self, outputs: &Outputs) {
        let lead = self.lead.save(&mut self.fram, outputs.output_lead);
        let charge = self.charge.save(&mut self.fram, outputs.charge);
        let failed = lead.is_err() || charge.is_err();
        if failed && !self.failed {
            warn!("The FRAM could not be written");
        }
        self.failed = failed;
    }
}

/// The pins and messages, as the step loop uses them.
struct BmsIo {
    bms: Bms,
    contactors: ContactorPins,
    analog: AnalogPins,
    transceiver: Transceiver,
    memory: Memory,
    config: Config,
    /// What was last logged.
    state: BmsState,
}

impl Io<BmsController> for BmsIo {
    fn inputs(&mut self, _now: Instant) -> Inputs {
        let readings = self.analog.sample(CURRENTS.take().into_samples());
        Inputs {
            currents: readings.currents(),
            // No driver for the cell boards yet.
            boards: [BoardReading::default(); BOARDS],
            voltages: readings.voltages(),
            contacts: CONTACTS.try_take(),
            safe_power: readings.has_safe_power(),
            received: RECEIVED.take(),
        }
    }

    fn config(&self) -> &Config {
        &self.config
    }

    fn apply(&mut self, outputs: Outputs) {
        self.contactors.apply(outputs.contactors);
        if outputs.sleep == SleepStatus::Awake {
            TO_SEND.signal(Messages::new(self.bms, &outputs));
        }
        if outputs.read_contacts {
            READ_CONTACTS.signal(());
        }
        // After everything that is urgent.
        self.memory.save(&outputs);

        if outputs.status.state != self.state {
            self.state = outputs.status.state;
            info!("State: {}", Debug2Format(&self.state));
        }
        if outputs.reset {
            info!("Resetting into the bootloader");
            SCB::sys_reset();
        }
        if outputs.sleep == SleepStatus::MaySleep {
            info!("Going to sleep");
            self.transceiver.sleep();
            info!("Traffic on Aphid-CAN kept the supply on");
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let board = Board::new(embassy_stm32::init(Clock::config()));
    spawner.spawn(unwrap!(measure::sample_current(board.shunt)));
    spawner.spawn(unwrap!(measure::read_contacts(board.contacts)));

    let bms = board.pack_id.read().await;
    info!("BMS started in the pack {}", Debug2Format(&bms));
    spawner.spawn(unwrap!(messages::receive(board.from_aphid_can, bms)));
    spawner.spawn(unwrap!(messages::send(board.to_aphid_can)));

    let mut memory = Memory::new(board.fram);
    let stored = memory.load();
    if stored.output_lead.is_none() {
        warn!("The state of the V_out lead could not be loaded");
    }

    let io = BmsIo {
        bms,
        contactors: board.contactors,
        analog: board.analog,
        transceiver: board.transceiver,
        memory,
        config: Config::default(),
        state: BmsState::default(),
    };
    let application = BmsController::new(Clock::now(), bms, stored);
    // No other task is guarded, see `measure` and `messages`.
    StepLoop::new(board.watchdog, application, io, [])
        .run()
        .await
}
