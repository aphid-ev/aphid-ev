//! The tasks that receive and send messages. They decode what arrives and
//! leave it for the next step, and decide nothing.
//!
//! None of them is guarded by the watchdog. When one that receives stops, its
//! messages stop, and the application already treats that as a fault. When one
//! that sends stops, the BMS controllers, the inverter or the supervisor miss the
//! VCM.

use aphid_can::{AliveCounter, ContactorCommand, Message as AphidCanMessage, Numbered};
use boot_protocol::Frame as BootFrame;
use defmt::warn;
use ecu_common::Mailbox;
use embassy_futures::select::{Either, select};
use embassy_stm32::can::{BufferedCanReceiver, BufferedCanSender, CanRx, CanTx};
use embassy_stm32::mode::Async;
use embassy_stm32::usart::{RingBufferedUartRx, UartTx};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embedded_can::Id;
use ev_can::Message as EvCanMessage;
use parameters::{Answer, Frame, NodeId, Request};
use vcm_common::link::{MainToSupervisor, Message, SupervisorToMainDecoder};
use vcm_control::inputs::Received;
use vcm_control::outputs::EvCanFrames;
use vcm_control::service::Bus;

use crate::gateway::FORWARDER;

/// The messages that have arrived since the last step.
pub static RECEIVED: Mailbox<Received> = Mailbox::new();
/// What the last step sends. Each is replaced by the next step if it has not
/// been sent by then.
pub static TO_EV_CAN: Signal<CriticalSectionRawMutex, EvCanFrames> = Signal::new();
pub static TO_BMS: Signal<CriticalSectionRawMutex, ContactorCommand> = Signal::new();
/// Has something only in the steps with a message for the display or the
/// manager.
pub static STATUS: Signal<CriticalSectionRawMutex, Numbered<AphidCanMessage>> = Signal::new();
/// The last request of the service tool, with the node it is for, until the next
/// step answers it. The tool sends the next one after the answer.
pub static REQUEST: Signal<CriticalSectionRawMutex, (NodeId, Request)> = Signal::new();
/// The answer, with the node that it is from.
pub static ANSWER: Signal<CriticalSectionRawMutex, (NodeId, Answer)> = Signal::new();
pub static TO_SUPERVISOR: Signal<CriticalSectionRawMutex, MainToSupervisor> = Signal::new();

/// Receives EV-CAN. A bus error or a frame that does not decode is dropped.
#[embassy_executor::task]
pub async fn receive_ev_can(mut can: CanRx<'static>) -> ! {
    loop {
        let Ok(envelope) = can.read().await else {
            continue;
        };
        FORWARDER.pass(Bus::EvCan, &envelope.frame);
        if let Ok(message) = EvCanMessage::from_can(&envelope.frame) {
            RECEIVED.put(|received| received.receive_ev_can(message));
        }
    }
}

/// Receives Aphid-CAN, as [`receive_ev_can`] does EV-CAN. An update of the supervisor fills
/// the bus, so the driver's interrupt takes the frames out of the controller.
#[embassy_executor::task]
pub async fn receive_aphid_can(can: BufferedCanReceiver) -> ! {
    loop {
        let Ok(envelope) = can.receive().await else {
            continue;
        };
        FORWARDER.pass(Bus::AphidCan, &envelope.frame);
        if let Ok((message, counter)) = AphidCanMessage::from_can(&envelope.frame) {
            RECEIVED.put(|received| received.receive_aphid_can(message, counter));
        } else if let Ok(frame) = Frame::from_can(&envelope.frame)
            && let Ok(request) = Request::from_frame(&frame)
        {
            REQUEST.signal(request);
        } else if let Id::Standard(id) = envelope.frame.id()
            && let Some(frame) = BootFrame::new(id.as_raw(), envelope.frame.data())
        {
            // No message of the car has the identifier of a job.
            RECEIVED.put(|received| {
                received.receive_boot(&frame);
                received.service.receive_aphid_can(frame.id());
            });
        }
    }
}

/// Sends the frames of each step on EV-CAN, and between them those that the
/// gateway passes.
///
/// While the controller is off the bus this waits, with up to three frames in
/// the controller. They go out when it is back, followed by the newest.
#[embassy_executor::task]
pub async fn send_ev_can(mut can: CanTx<'static>) -> ! {
    loop {
        let frames = match select(TO_EV_CAN.wait(), FORWARDER.next(Bus::EvCan)).await {
            Either::First(frames) => frames,
            Either::Second(frame) => {
                can.write(&frame).await;
                continue;
            }
        };
        for message in frames.messages() {
            // `None` only for a message that the VCM does not send.
            if let Some(frame) = message.to_can() {
                can.write(&frame).await;
            }
        }
    }
}

/// Sends the contactor command of each step on Aphid-CAN. It waits off the bus as
/// [`send_ev_can`] does. The BMS controllers are then blocked, and no old
/// command closes a contactor.
///
/// The controller sends in the order of the writes. The contactor command of a
/// step is written first, then at most two other frames, and then those that the
/// gateway passes. A command waits behind at most the three frames in the
/// controller and the [`APHID_CAN_SEND_BUFFER`](crate::board::APHID_CAN_SEND_BUFFER).
#[embassy_executor::task]
pub async fn send_aphid_can(mut can: BufferedCanSender) -> ! {
    let mut commands = AliveCounter::default();
    loop {
        let command = match select(TO_BMS.wait(), FORWARDER.next(Bus::AphidCan)).await {
            Either::First(command) => AphidCanMessage::ContactorCommand(command),
            Either::Second(frame) => {
                can.write(frame).await;
                continue;
            }
        };
        if let Some(frame) = command.to_can(commands) {
            can.write(frame).await;
        }
        commands = commands.next();
        if let Some(Numbered { message, counter }) = STATUS.try_take()
            && let Some(frame) = message.to_can(counter)
        {
            can.write(frame).await;
        }
        if let Some((node, answer)) = ANSWER.try_take()
            && let Some(frame) = answer.to_frame(node).to_can()
        {
            can.write(frame).await;
        }
    }
}

/// Receives the supervisor's messages on the serial link.
#[embassy_executor::task]
pub async fn receive_supervisor(mut uart: RingBufferedUartRx<'static>) -> ! {
    let mut decoder = SupervisorToMainDecoder::new();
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
                Some(Ok(message)) => {
                    RECEIVED.put(|received| received.supervisor = Some(message));
                }
                Some(Err(error)) => warn!("Dropped a frame from the supervisor: {}", error),
                None => {}
            }
        }
    }
}

/// Sends the message of each step to the supervisor.
#[embassy_executor::task]
pub async fn send_supervisor(mut uart: UartTx<'static, Async>) -> ! {
    let mut buffer = [0; MainToSupervisor::FRAME_SIZE];
    loop {
        let message = TO_SUPERVISOR.wait().await;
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
