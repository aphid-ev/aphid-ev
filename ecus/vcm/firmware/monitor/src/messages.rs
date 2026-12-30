//! The tasks that receive and send messages. They decode what arrives and
//! leave it for the next step, and decide nothing.
//!
//! None of them is guarded by the watchdog. When one stops, its messages
//! stop, and the application already treats that as a fault: the torque
//! request and the main MCU both time out. The main MCU does the same when
//! the monitor falls silent.

use core::cell::Cell;

use defmt::warn;
use embassy_stm32::can::CanRx;
use embassy_stm32::mode::Async;
use embassy_stm32::usart::{RingBufferedUartRx, UartTx};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use ev_can::Message as EvCanMessage;
use vcm_common::link::{MainToMonitorDecoder, Message, MonitorToMain};
use vcm_supervisor::Inputs;

/// What has arrived since the last step.
pub static RECEIVED: Mailbox = Mailbox::new();
/// The newest message to the main MCU.
pub static TO_MAIN: Signal<CriticalSectionRawMutex, MonitorToMain> = Signal::new();

/// The messages for the next step. Only the fields of [`Inputs`] that are
/// messages are used. A newer message replaces an older one of its kind.
/// `None` when nothing has arrived.
pub struct Mailbox(Mutex<CriticalSectionRawMutex, Cell<Option<Inputs>>>);

impl Mailbox {
    const fn new() -> Self {
        Self(Mutex::new(Cell::new(None)))
    }

    /// Takes what has arrived and leaves the mailbox empty.
    pub fn take(&self) -> Inputs {
        self.0.lock(Cell::take).unwrap_or_default()
    }

    fn put(&self, message: impl FnOnce(&mut Inputs)) {
        self.0.lock(|cell| {
            let mut inputs = cell.take().unwrap_or_default();
            message(&mut inputs);
            cell.set(Some(inputs));
        });
    }
}

/// Receives EV-CAN. A bus error or a frame that does not decode is dropped.
#[embassy_executor::task]
pub async fn receive_ev_can(mut can: CanRx<'static>) -> ! {
    loop {
        if let Ok(envelope) = can.read().await
            && let Ok(message) = EvCanMessage::from_can(&envelope.frame)
        {
            RECEIVED.put(|inputs| inputs.receive_ev_can(message));
        }
    }
}

/// Receives the main MCU's messages on the serial link.
#[embassy_executor::task]
pub async fn receive_main(mut uart: RingBufferedUartRx<'static>) -> ! {
    let mut decoder = MainToMonitorDecoder::new();
    let mut buffer = [0; 32];
    loop {
        let bytes = match uart.read(&mut buffer).await {
            Ok(len) => buffer.get(..len).unwrap_or_default(),
            // The next read starts the receiver again. The CRC finds the
            // frame that lost bytes.
            Err(error) => {
                warn!("Serial link: {}", error);
                continue;
            }
        };
        for byte in bytes {
            match decoder.push(*byte) {
                Some(Ok(message)) => RECEIVED.put(|inputs| inputs.main = Some(message)),
                Some(Err(error)) => warn!("Dropped a frame from the main MCU: {}", error),
                None => {}
            }
        }
    }
}

/// Sends the monitor's message to the main MCU after each step.
#[embassy_executor::task]
pub async fn send_main(mut uart: UartTx<'static, Async>) -> ! {
    let mut buffer = [0; MonitorToMain::FRAME_SIZE];
    loop {
        let message = TO_MAIN.wait().await;
        match message.encode(&mut buffer) {
            Ok(frame) => {
                if let Err(error) = uart.write(frame).await {
                    warn!("Serial link: {}", error);
                }
            }
            Err(error) => warn!("Could not encode a message: {}", error),
        }
    }
}
