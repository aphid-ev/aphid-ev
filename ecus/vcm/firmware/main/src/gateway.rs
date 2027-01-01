//! The queues between EV-CAN and Aphid-CAN. `vcm-control` decides in every step what
//! passes, and nothing else in this binary sends a received frame on the other
//! bus.

use core::cell::Cell;

use defmt::warn;
use embassy_stm32::can::Frame;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embedded_can::Id;
use vcm_control::service::{Bus, Gateway};

/// A whole block of the bootloader with its command, in case EV-CAN is busy.
const QUEUE: usize = 1 + boot_protocol::MAX_BLOCK_LEN / boot_protocol::SUB_BLOCK_LEN;

pub static FORWARDER: Forwarder = Forwarder::new();

/// Passes frames from the tasks that receive to those that send.
pub struct Forwarder {
    gateway: Mutex<CriticalSectionRawMutex, Cell<Gateway>>,
    to_ev_can: Channel<CriticalSectionRawMutex, Frame, QUEUE>,
    to_aphid_can: Channel<CriticalSectionRawMutex, Frame, QUEUE>,
}

impl Forwarder {
    const fn new() -> Self {
        Self {
            gateway: Mutex::new(Cell::new(Gateway::Closed)),
            to_ev_can: Channel::new(),
            to_aphid_can: Channel::new(),
        }
    }

    /// Takes the gateway from a step. A change drops the frames that wait, so that
    /// none goes out after the gateway has closed.
    pub fn set(&self, gateway: Gateway) {
        if self.gateway.lock(|cell| cell.replace(gateway)) != gateway {
            self.to_ev_can.clear();
            self.to_aphid_can.clear();
        }
    }

    /// Queues a received frame for the other bus if the gateway lets it pass. It
    /// never waits. A full queue drops the frame. The block then fails, and the
    /// update has to be run again.
    pub fn pass(&self, from: Bus, frame: &Frame) {
        let Id::Standard(id) = frame.id() else {
            return;
        };
        let gateway = self.gateway.lock(Cell::get);
        if let Some(to) = gateway.forward(from, id.as_raw())
            && self.queue(to).try_send(*frame).is_err()
        {
            warn!("The gateway dropped a frame");
        }
    }

    /// The next frame to send on `to`.
    pub async fn next(&self, to: Bus) -> Frame {
        self.queue(to).receive().await
    }

    fn queue(&self, to: Bus) -> &Channel<CriticalSectionRawMutex, Frame, QUEUE> {
        match to {
            Bus::EvCan => &self.to_ev_can,
            Bus::AphidCan => &self.to_aphid_can,
        }
    }
}
