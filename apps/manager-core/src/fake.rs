//! A fake bus with one node that runs the bootloader's logic on the host,
//! built from the same `boot-protocol` pieces as the real bootloader.
//!
//! The node keeps time with tokio's clock. It catches up whenever a frame goes
//! to it or is taken from it, so its wakeup window closes on time.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use boot_protocol::image::{self, SoftwareCrc32};
use boot_protocol::{
    Block, Command, Error, ImageError, MAX_BLOCK_LEN, NodeId, POWER_ON_WINDOW_MS, ResetCause,
    SemVer, Timeout, check_program,
};
use can_usb_host::TimedEvent;
use can_usb_protocol::{BusEvent, DeviceInfo, FirmwareVersion, FrameId, PROTOCOL_VERSION};
use tokio::time::Instant;

use crate::bus::{Bus, BusError, Frame};
use crate::session::{End, Interface};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// Without power: it neither sends nor hears anything.
    Off,
    /// Just reset with a valid image, waiting for **Catch bootloader**.
    Wakeup,
    Bootloader,
    /// Running an application, which ignores the bootloader's frames but
    /// resets when it is asked to.
    Application,
}

pub struct FakeNode {
    id: NodeId,
    flash: Vec<u8>,
    state: NodeState,
    outbox: VecDeque<Frame>,
    block: Option<(Block<MAX_BLOCK_LEN>, u16)>,
    wakeup: Option<Result<SemVer, ImageError>>,
    running: Option<SemVer>,
    blocks_written: usize,
    erases: usize,
    power_loss_after: Option<usize>,
    corrupt_writes: bool,
    fail_writes: bool,
    lost_catches: usize,
    refuses_reset: bool,
    loses_wakeup: bool,
    /// The wait for **Catch bootloader**, and the time it has counted up to.
    window: Option<(Timeout, Instant)>,
    /// When the supply goes off and comes back.
    power_cycle: Option<(Instant, Instant)>,
}

impl FakeNode {
    /// A node with an erased application region of `region_len` bytes.
    /// [`NodeState::Wakeup`] powers it on, so it has sent its wakeup frame. It
    /// has no valid image then, so it stays in its bootloader.
    pub fn new(id: NodeId, region_len: usize, state: NodeState) -> Self {
        let mut node = Self {
            id,
            flash: vec![0xff; region_len],
            state,
            outbox: VecDeque::new(),
            block: None,
            wakeup: None,
            running: None,
            blocks_written: 0,
            erases: 0,
            power_loss_after: None,
            corrupt_writes: false,
            fail_writes: false,
            lost_catches: 0,
            refuses_reset: false,
            loses_wakeup: false,
            window: None,
            power_cycle: None,
        };

        if state == NodeState::Wakeup {
            node.power_on();
        }

        node
    }

    pub fn power_on(&mut self) {
        self.reset(ResetCause::PowerOn, Instant::now());
    }

    /// Resets the node: it checks its image and sends a wakeup frame.
    fn reset(&mut self, cause: ResetCause, at: Instant) {
        self.outbox.clear();
        self.block = None;
        self.running = None;

        let image = self.validate();
        self.wakeup = Some(image);
        if !self.loses_wakeup {
            self.outbox.push_back(Frame::wakeup(self.id, &image));
        }

        self.window = cause
            .wakeup_window(&image, POWER_ON_WINDOW_MS)
            .map(|window| (window, at));
        self.state = match self.window {
            Some(_) => NodeState::Wakeup,
            None => NodeState::Bootloader,
        };
    }

    /// Ends the wakeup window without a catch.
    pub fn let_window_close(&mut self) {
        if self.state == NodeState::Wakeup
            && let Ok(version) = self.validate()
        {
            self.start(version);
        }
    }

    /// Takes the supply away at `off` and gives it back at `on`.
    pub fn switch_off_and_on(&mut self, off: Instant, on: Instant) {
        self.power_cycle = Some((off, on));
    }

    /// Does what the node has done on its own until now.
    fn catch_up(&mut self) {
        const TICK: Duration = Duration::from_millis(1);
        let now = Instant::now();

        if let Some((off, on)) = self.power_cycle {
            if now >= on {
                self.power_cycle = None;
                self.reset(ResetCause::PowerOn, on);
            } else if now >= off {
                self.state = NodeState::Off;
                self.running = None;
            }
        }

        while self.state == NodeState::Wakeup
            && let Some((window, counted)) = &mut self.window
            && *counted + TICK <= now
        {
            *counted += TICK;
            if window.tick() {
                self.let_window_close();
            }
        }
    }

    /// Puts an image in flash, as if a probe had written it.
    pub fn install(&mut self, image: &[u8]) {
        self.flash[..image.len()].copy_from_slice(image);
    }

    pub fn lose_power_after_blocks(&mut self, blocks: usize) {
        self.power_loss_after = Some(blocks);
    }

    /// Flips a bit in every block after its CRC check, like a bad write.
    pub fn corrupt_writes(&mut self) {
        self.corrupt_writes = true;
    }

    /// Makes the flash peripheral report a failure on every write.
    pub fn fail_writes(&mut self) {
        self.fail_writes = true;
    }

    /// Loses the next `count` **Catch bootloader** frames, like a receive
    /// FIFO that is full.
    pub fn lose_catches(&mut self, count: usize) {
        self.lost_catches = count;
    }

    /// Makes the next wakeup frames get lost on the bus.
    pub fn lose_wakeup(&mut self, lost: bool) {
        self.loses_wakeup = lost;
    }

    /// Makes the application refuse **Reset request**, like a VCM that is
    /// ready to drive.
    pub fn refuse_reset(&mut self) {
        self.refuses_reset = true;
    }

    pub fn state(&self) -> NodeState {
        self.state
    }

    pub fn flash(&self) -> &[u8] {
        &self.flash
    }

    /// What the last wakeup frame reported.
    pub fn wakeup(&self) -> Option<Result<SemVer, ImageError>> {
        self.wakeup
    }

    /// The version of the application the node started, if it is running one.
    pub fn running(&self) -> Option<SemVer> {
        self.running
    }

    pub fn blocks_written(&self) -> usize {
        self.blocks_written
    }

    pub fn erases(&self) -> usize {
        self.erases
    }

    fn validate(&self) -> Result<SemVer, ImageError> {
        image::validate(&self.flash, &mut SoftwareCrc32)
    }

    fn start(&mut self, version: SemVer) {
        self.state = NodeState::Application;
        self.running = Some(version);
    }

    fn respond(&mut self, result: boot_protocol::Result<()>) {
        self.outbox.push_back(Frame::response(result));
    }

    fn handle(&mut self, frame: &Frame) {
        match self.state {
            NodeState::Off => {}
            NodeState::Application => {
                if frame.as_reset_request() == Some(self.id) && !self.refuses_reset {
                    self.reset(ResetCause::Other, Instant::now());
                }
            }
            NodeState::Wakeup => {
                if frame.is_catch(self.id) {
                    match self.lost_catches.checked_sub(1) {
                        Some(left) => self.lost_catches = left,
                        None => self.state = NodeState::Bootloader,
                    }
                }
            }
            NodeState::Bootloader if self.block.is_some() => self.collect(frame),
            NodeState::Bootloader => self.command(frame),
        }
    }

    fn command(&mut self, frame: &Frame) {
        match frame.as_command(self.id) {
            Some(Ok(Command::Start)) => match self.validate() {
                Ok(version) => self.start(version),
                Err(_) => self.respond(Err(Error::InvalidImage)),
            },
            Some(Ok(Command::Erase)) => {
                self.flash.fill(0xff);
                self.erases += 1;
                self.respond(Ok(()));
            }
            Some(Ok(Command::Program { offset, len, crc })) => {
                match check_program(offset, len, self.flash.len() as u32)
                    .and_then(|()| Block::new(offset, len as usize))
                {
                    Ok(block) => self.block = Some((block, crc)),
                    Err(error) => self.respond(Err(error)),
                }
            }
            Some(Err(error)) => self.respond(Err(error)),
            None => {}
        }
    }

    fn collect(&mut self, frame: &Frame) {
        let Some(sub_block) = frame.as_block_data(self.id) else {
            return;
        };
        let Some((block, crc)) = self.block.as_mut() else {
            return;
        };

        let result = match block.insert(&sub_block) {
            Ok(false) => return,
            Ok(true) => block.validate(*crc),
            Err(error) => Err(error),
        };
        let (block, _) = self.block.take().expect("collecting a block");

        let result = result.and_then(|()| self.write(&block));
        if self.state != NodeState::Off {
            self.respond(result);
        }
    }

    /// Writes like flash does: only over erased bytes.
    fn write(&mut self, block: &Block<MAX_BLOCK_LEN>) -> boot_protocol::Result<()> {
        let start = block.offset() as usize;
        let target = &mut self.flash[start..start + block.data().len()];

        if self.fail_writes || target.iter().any(|byte| *byte != 0xff) {
            return Err(Error::Program);
        }

        target.copy_from_slice(block.data());
        if self.corrupt_writes {
            target[0] ^= 0x01;
        }

        self.blocks_written += 1;
        if self.power_loss_after == Some(self.blocks_written) {
            self.power_loss_after = None;
            self.state = NodeState::Off;
        }

        Ok(())
    }
}

/// Frames the CAN/USB interface holds while nobody acknowledges.
const HELD_FRAMES: usize = 64;

/// A bus with one [`FakeNode`] on it. Frames reach the node at once, and
/// its answers queue up for [`Bus::receive`].
pub struct FakeBus {
    pub node: FakeNode,
    sent: usize,
    /// The frames for a node that is off, when no other node acknowledges
    /// them. They are lost when this is `None`.
    held: Option<VecDeque<Frame>>,
}

impl FakeBus {
    pub fn new(node: FakeNode) -> Self {
        Self {
            node,
            sent: 0,
            held: None,
        }
    }

    /// Leaves the node alone on the bus. The interface then keeps the frames
    /// it cannot send, and takes no more when it is full.
    pub fn hold_frames_while_off(&mut self) {
        self.held = Some(VecDeque::new());
    }

    /// Lets time pass for the node and gives it the frames it missed.
    fn catch_up(&mut self) {
        self.node.catch_up();
        if self.node.state != NodeState::Off
            && let Some(held) = &mut self.held
        {
            for frame in held.drain(..) {
                self.node.handle(&frame);
            }
        }
    }

    /// Takes a frame from the programmer, unless the interface is full.
    fn take(&mut self, frame: &Frame) -> bool {
        self.catch_up();
        match &mut self.held {
            Some(held) if self.node.state == NodeState::Off => {
                if held.len() == HELD_FRAMES {
                    return false;
                }
                held.push_back(*frame);
            }
            _ => self.node.handle(frame),
        }
        self.sent += 1;
        true
    }

    /// The next frame from the node, if it has sent one.
    fn next_frame(&mut self) -> Option<Frame> {
        self.catch_up();
        self.node.outbox.pop_front()
    }

    /// How many frames the programmer has sent.
    pub fn sent(&self) -> usize {
        self.sent
    }

    /// The programmer opens the interface again: frames the node sent
    /// before then are gone.
    pub fn reconnect(&mut self) {
        self.node.outbox.clear();
    }
}

impl Bus for FakeBus {
    async fn send(&mut self, frames: &[Frame]) -> Result<(), BusError> {
        for frame in frames {
            if !self.take(frame) {
                std::future::pending::<()>().await;
            }
        }
        Ok(())
    }

    async fn receive(&mut self) -> Result<Frame, BusError> {
        match self.next_frame() {
            Some(frame) => Ok(frame),
            None => std::future::pending().await,
        }
    }
}

/// A [`FakeBus`] behind a CAN/USB interface. The test keeps a clone while a
/// session owns another.
#[derive(Clone)]
pub struct FakeInterface(Arc<Mutex<Plugged>>);

struct Plugged {
    bus: FakeBus,
    /// Events the interface reports on top of the frames of the node.
    events: VecDeque<BusEvent>,
    unplugged: bool,
    begin: Instant,
    waker: Option<Waker>,
}

impl FakeInterface {
    pub const INFO: DeviceInfo = DeviceInfo {
        protocol_version: PROTOCOL_VERSION,
        firmware_version: FirmwareVersion {
            major: 1,
            minor: 2,
            patch: 3,
        },
        serial: [0xab; DeviceInfo::SERIAL_LEN],
    };

    pub fn new(bus: FakeBus) -> Self {
        Self(Arc::new(Mutex::new(Plugged {
            bus,
            events: VecDeque::new(),
            unplugged: false,
            begin: Instant::now(),
            waker: None,
        })))
    }

    fn plugged(&self) -> MutexGuard<'_, Plugged> {
        self.0.lock().unwrap()
    }

    /// Looks at the bus, or changes something on it.
    pub fn with_bus<T>(&self, look: impl FnOnce(&mut FakeBus) -> T) -> T {
        let mut plugged = self.plugged();
        let result = look(&mut plugged.bus);
        plugged.wake();
        result
    }

    pub fn report(&self, events: impl IntoIterator<Item = BusEvent>) {
        let mut plugged = self.plugged();
        plugged.events.extend(events);
        plugged.wake();
    }

    pub fn unplug(&self) {
        let mut plugged = self.plugged();
        plugged.unplugged = true;
        plugged.wake();
    }

    /// Whether a session still owns a clone.
    pub fn is_in_use(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

impl Plugged {
    fn wake(&mut self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }

    fn next_event(&mut self) -> Option<TimedEvent> {
        let time_us = self.begin.elapsed().as_micros() as u64;
        let event = self.events.pop_front().or_else(|| {
            let frame = self.bus.next_frame()?;
            Some(BusEvent::Frame {
                timestamp_us: time_us as u32,
                frame: can_usb_protocol::Frame::new(frame.id(), frame.data()).unwrap(),
            })
        })?;

        Some(TimedEvent { time_us, event })
    }

    /// `result` if there is one. Otherwise `cx` is woken at the next change.
    fn ready<T>(&mut self, result: Option<T>, cx: &mut Context<'_>) -> Poll<Result<T, End>> {
        if self.unplugged {
            return Poll::Ready(Err(End::Unplugged));
        }
        if result.is_none() {
            self.waker = Some(cx.waker().clone());
        }
        result.map_or(Poll::Pending, |result| Poll::Ready(Ok(result)))
    }
}

impl Interface for FakeInterface {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Result<TimedEvent, End>> {
        let mut plugged = self.plugged();
        let event = plugged.next_event();
        plugged.ready(event, cx)
    }

    fn poll_send(
        &mut self,
        frame: &can_usb_protocol::Frame,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), End>> {
        let FrameId::Standard(id) = frame.id() else {
            panic!("the manager sends only standard frames");
        };
        let frame = Frame::new(id, frame.data()).unwrap();

        let mut plugged = self.plugged();
        let taken = plugged.bus.take(&frame).then_some(());
        plugged.ready(taken, cx)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), End>> {
        self.plugged().ready(Some(()), cx)
    }
}
