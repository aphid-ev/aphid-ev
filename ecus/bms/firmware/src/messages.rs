//! The tasks that receive and send on Aphid-CAN. They decode what arrives and
//! leave it for the next step, and decide nothing.
//!
//! Neither is guarded by the watchdog. When the one that receives stops, the
//! contactor command is lost and the application opens the contactors. When the
//! one that sends stops, the VCM misses the BMS and opens them.

use aphid_can::{AliveCounter, Bms, Message};
use bms_control::Outputs;
use bms_control::inputs::Received;
use boot_protocol::Frame as BootFrame;
use ecu_common::Mailbox;
use embassy_stm32::can::{BufferedCanReceiver, BufferedCanSender};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embedded_can::Id;
use parameters::{Frame, Request};

/// The messages that have arrived since the last step.
pub static RECEIVED: Mailbox<Received> = Mailbox::new();
/// What the last step sends. The next step replaces it if it has not been sent
/// by then.
pub static TO_SEND: Signal<CriticalSectionRawMutex, Messages> = Signal::new();

/// The messages of one step, in the order in which they are sent.
pub struct Messages([Option<Message>; 5]);

impl Messages {
    pub fn new(bms: Bms, outputs: &Outputs) -> Self {
        Self([
            Some(Message::BmsStatus(bms, outputs.status)),
            Some(Message::BmsMeasurements(bms, outputs.measurements)),
            outputs
                .cell_extremes
                .map(|extremes| Message::CellExtremes(bms, extremes)),
            outputs
                .cell_voltages
                .map(|voltages| Message::CellVoltages(bms, voltages)),
            outputs
                .cell_temperatures
                .map(|temperatures| Message::CellTemperatures(bms, temperatures)),
        ])
    }
}

/// Receives Aphid-CAN for `bms`. A bus error or a frame that does not decode is
/// dropped.
#[embassy_executor::task]
pub async fn receive(can: BufferedCanReceiver, bms: Bms) -> ! {
    loop {
        let Ok(envelope) = can.receive().await else {
            continue;
        };
        if let Ok((message, counter)) = Message::from_can(&envelope.frame) {
            RECEIVED.put(|received| received.receive_aphid_can(message, counter));
        } else if let Ok(frame) = Frame::from_can(&envelope.frame)
            && let Ok((_, request)) = Request::from_frame(&frame)
        {
            RECEIVED.put(|received| received.receive_request(&request));
        } else if let Id::Standard(id) = envelope.frame.id()
            && let Some(frame) = BootFrame::new(id.as_raw(), envelope.frame.data())
        {
            RECEIVED.put(|received| received.receive_boot(bms, &frame));
        }
    }
}

/// Sends the messages of each step on Aphid-CAN.
///
/// While the controller is off the bus this waits, with up to four frames that
/// go out when it is back. They are followed by the newest.
#[embassy_executor::task]
pub async fn send(mut can: BufferedCanSender) -> ! {
    // One for each kind of message.
    let mut counters = [AliveCounter::default(); 5];
    loop {
        let Messages(messages) = TO_SEND.wait().await;
        for (message, counter) in messages.iter().zip(&mut counters) {
            let Some(message) = message else {
                continue;
            };
            // `None` only for an identifier that the controller refuses.
            if let Some(frame) = message.to_can(*counter) {
                can.write(frame).await;
            }
            *counter = counter.next();
        }
    }
}
