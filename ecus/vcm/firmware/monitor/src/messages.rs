//! The tasks that receive and send messages. They decode what arrives and
//! leave it for the next step, and decide nothing.
//!
//! None of them is guarded by the watchdog. When one stops, its messages
//! stop, and the application already treats that as a fault: the torque
//! request and the main MCU both time out. The main MCU does the same when
//! the supervisor falls silent.

use boot_protocol::Frame as BootFrame;
use defmt::warn;
use ecu_common::Mailbox;
use embassy_stm32::can::CanRx;
use embassy_stm32::mode::Async;
use embassy_stm32::usart::{RingBufferedUartRx, UartTx};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embedded_can::Id;
use ev_can::Message as EvCanMessage;
use vcm_common::link::{MainToSupervisorDecoder, Message, SupervisorToMain};
use vcm_supervision::Inputs;

/// What has arrived since the last step. Only the fields of [`Inputs`] that
/// are messages are used.
pub static RECEIVED: Mailbox<Inputs> = Mailbox::new();
/// The newest message to the main MCU.
pub static TO_MAIN: Signal<CriticalSectionRawMutex, SupervisorToMain> = Signal::new();

/// Receives EV-CAN. A bus error or a frame that does not decode is dropped.
#[embassy_executor::task]
pub async fn receive_ev_can(mut can: CanRx<'static>) -> ! {
    loop {
        let Ok(envelope) = can.read().await else {
            continue;
        };
        if let Ok(message) = EvCanMessage::from_can(&envelope.frame) {
            RECEIVED.put(|inputs| inputs.receive_ev_can(message));
        } else if let Id::Standard(id) = envelope.frame.id()
            && let Some(frame) = BootFrame::new(id.as_raw(), envelope.frame.data())
        {
            RECEIVED.put(|inputs| inputs.receive_boot(&frame));
        }
    }
}

/// Receives the main MCU's messages on the serial link.
#[embassy_executor::task]
pub async fn receive_main(mut uart: RingBufferedUartRx<'static>) -> ! {
    let mut decoder = MainToSupervisorDecoder::new();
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

/// Sends the supervisor's message to the main MCU after each step.
#[embassy_executor::task]
pub async fn send_main(mut uart: UartTx<'static, Async>) -> ! {
    let mut buffer = [0; SupervisorToMain::FRAME_SIZE];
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
