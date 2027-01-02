//! One simulated ECU, built from the same `boot-protocol` pieces as the real
//! bootloader.

use std::collections::VecDeque;
use std::time::Duration;

use boot_protocol::image::{self, HEADER_OFFSET, MIN_IMAGE_LEN, SoftwareCrc32};
use boot_protocol::{
    Block, Command, EcuType, Error, ImageError, ImageHeader, MAX_BLOCK_LEN, NodeId,
    POWER_ON_WINDOW_MS, ResetCause, SemVer, Timeout, check_program,
};
use parameters::{Answer, Request};
use tokio::time::Instant;

use crate::bus::Frame;
use crate::simulation::application::Application;
use crate::simulation::memory::Memory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// Without power: it neither sends nor hears anything.
    Off,
    /// The transceiver waits for a frame that wakes the node.
    Asleep,
    /// Just reset with a valid image, waiting for **Catch bootloader**.
    Wakeup,
    Bootloader,
    /// Running an application. It sends its messages, answers the parameter
    /// protocol, and resets into the bootloader when it is asked to.
    Application,
}

/// A simulated ECU, with its flash and the memory for its parameters.
///
/// It can also be made to fail in the ways that a real one does.
pub struct Node {
    id: NodeId,
    flash: Vec<u8>,
    memory: Memory,
    state: NodeState,
    /// Present in [`NodeState::Application`].
    application: Option<Application>,
    /// What the node has sent, and when.
    sent: Vec<(Instant, Frame)>,
    block: Option<(Block<MAX_BLOCK_LEN>, u16)>,
    wakeup: Option<Result<SemVer, ImageError>>,
    blocks_written: usize,
    erases: usize,
    power_loss_after: Option<usize>,
    corrupt_writes: bool,
    fail_writes: bool,
    lost_catches: usize,
    lost_answers: usize,
    answer_delay: Duration,
    /// Answers that wait for the end of their delay.
    delayed: VecDeque<(Instant, Frame)>,
    change_answer: Option<Box<dyn Fn(Answer) -> Answer + Send>>,
    refuses_reset: bool,
    loses_wakeup: bool,
    /// The wait for **Catch bootloader**, and the time it has counted up to.
    window: Option<(Timeout, Instant)>,
    /// When the supply goes off and comes back.
    power_cycle: Option<(Instant, Instant)>,
}

impl Node {
    /// How finely the bootloader counts its wait for **Catch bootloader**.
    const TICK: Duration = Duration::from_millis(1);

    /// More than the 504 KiB for the application in the STM32G491.
    const REGION_LEN: usize = 1024 * 1024;

    /// A node that runs version `version` of its application.
    pub fn new(id: NodeId, version: SemVer) -> Self {
        let mut node = Self::blank(id);
        node.install(&Self::image(id.ecu(), version));
        node.start(version, Instant::now());
        node
    }

    /// A node without an application, which waits in its bootloader.
    pub fn blank(id: NodeId) -> Self {
        Self {
            id,
            flash: vec![0xff; Self::REGION_LEN],
            memory: Memory::new(),
            state: NodeState::Bootloader,
            application: None,
            sent: Vec::new(),
            block: None,
            wakeup: None,
            blocks_written: 0,
            erases: 0,
            power_loss_after: None,
            corrupt_writes: false,
            fail_writes: false,
            lost_catches: 0,
            lost_answers: 0,
            answer_delay: Duration::ZERO,
            delayed: VecDeque::new(),
            change_answer: None,
            refuses_reset: false,
            loses_wakeup: false,
            window: None,
            power_cycle: None,
        }
    }

    /// The smallest image that a bootloader starts. It holds no program.
    pub fn image(ecu: Option<EcuType>, version: SemVer) -> Vec<u8> {
        let mut bytes = vec![0; MIN_IMAGE_LEN.next_multiple_of(8)];
        bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(version, ecu).to_bytes());
        image::seal(&mut bytes).expect("there is room for the header");
        bytes
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Turns the supply on, also when it already is. The bootloader runs first.
    pub fn power_on(&mut self) {
        self.reset(ResetCause::PowerOn, Instant::now());
    }

    /// Takes the supply away. What was not saved is lost.
    pub fn switch_off(&mut self) {
        self.stop(NodeState::Off);
    }

    /// Lets the node sleep as with the key off. A version request or any frame
    /// of the bootloader's protocol wakes it, and the bootloader then runs
    /// first. The messages of the other simulated nodes do not.
    pub fn sleep(&mut self) {
        self.stop(NodeState::Asleep);
    }

    fn stop(&mut self, state: NodeState) {
        self.state = state;
        self.application = None;
        self.block = None;
        self.window = None;
        self.delayed.clear();
    }

    /// Resets the node: it checks its image and sends a wakeup frame.
    fn reset(&mut self, cause: ResetCause, at: Instant) {
        let image = self.validate();
        self.wakeup = Some(image);
        if !self.loses_wakeup {
            self.sent.push((at, Frame::wakeup(self.id, &image)));
        }

        let window = cause.wakeup_window(&image, POWER_ON_WINDOW_MS);
        self.stop(match window {
            Some(_) => NodeState::Wakeup,
            None => NodeState::Bootloader,
        });
        self.window = window.map(|window| (window, at));
    }

    /// Ends the wakeup window without a catch.
    pub fn let_window_close(&mut self) {
        if self.state == NodeState::Wakeup
            && let Ok(version) = self.validate()
        {
            let (_, counted) = self.window.expect("the window is open");
            self.start(version, counted);
        }
    }

    /// Takes the supply away at `off` and gives it back at `on`.
    pub fn switch_off_and_on(&mut self, off: Instant, on: Instant) {
        self.power_cycle = Some((off, on));
    }

    /// When the node next does something on its own.
    pub(super) fn next_change(&self) -> Option<Instant> {
        let own = match self.state {
            NodeState::Wakeup => self
                .window
                .as_ref()
                .map(|(_, counted)| *counted + Self::TICK),
            NodeState::Application => self
                .application
                .as_ref()
                .and_then(Application::next_message),
            NodeState::Off | NodeState::Asleep | NodeState::Bootloader => None,
        };
        let supply = self.power_cycle.map(|(off, on)| match self.state {
            NodeState::Off => on,
            _ => off,
        });

        let delayed = self.delayed.front().map(|(at, _)| *at);

        own.into_iter().chain(supply).chain(delayed).min()
    }

    /// Does what is due at `at`, a time from [`next_change`](Self::next_change).
    pub(super) fn run(&mut self, at: Instant) {
        match (self.power_cycle, self.state) {
            (Some((_, on)), NodeState::Off) if on <= at => {
                self.power_cycle = None;
                self.reset(ResetCause::PowerOn, on);
                return;
            }
            (Some((off, _)), state) if state != NodeState::Off && off <= at => {
                self.switch_off();
                return;
            }
            _ => {}
        }

        while let Some(answer) = self.delayed.pop_front_if(|(due, _)| *due <= at) {
            self.sent.push(answer);
        }
        if let Some(application) = &mut self.application {
            self.sent
                .extend(application.messages(at).map(|frame| (at, frame)));
        } else if let Some((window, counted)) = &mut self.window {
            *counted = at;
            if window.tick() {
                self.let_window_close();
            }
        }
    }

    /// Takes the frames that the node has sent.
    pub(super) fn take_sent(&mut self) -> Vec<(Instant, Frame)> {
        std::mem::take(&mut self.sent)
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

    /// Loses the next `count` answers to parameter requests.
    pub fn lose_answers(&mut self, count: usize) {
        self.lost_answers = count;
    }

    /// Sends each answer to a parameter request this much later.
    pub fn delay_answers(&mut self, delay: Duration) {
        self.answer_delay = delay;
    }

    /// Changes each answer to a parameter request, like a firmware of another
    /// version or a car in another state. The request has still been done.
    pub fn change_answers(&mut self, change: impl Fn(Answer) -> Answer + Send + 'static) {
        self.change_answer = Some(Box::new(change));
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
        self.application.as_ref().map(Application::version)
    }

    pub fn is_powered(&self) -> bool {
        !matches!(self.state, NodeState::Off | NodeState::Asleep)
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

    fn start(&mut self, version: SemVer, at: Instant) {
        self.stop(NodeState::Application);
        self.application = Some(Application::start(self.id, version, &mut self.memory, at));
    }

    fn respond(&mut self, result: boot_protocol::Result<()>, at: Instant) {
        self.sent.push((at, Frame::response(result)));
    }

    /// Wakes the node if it sleeps and `frame` has the pattern for that. The
    /// node does not hear the frame that wakes it.
    ///
    /// Other frames may have the pattern too. These always do.
    pub(super) fn wake_by(&mut self, frame: &Frame, at: Instant) {
        let is_version_request = frame
            .data()
            .try_into()
            .ok()
            .map(|data| parameters::Frame {
                id: frame.id(),
                data,
            })
            .and_then(|frame| Request::from_frame(&frame).ok())
            .is_some_and(|(_, request)| request == Request::FirmwareVersion);

        if self.state == NodeState::Asleep && (is_version_request || frame.is_from_programmer()) {
            self.reset(ResetCause::PowerOn, at);
        }
    }

    /// Hears `frame`. `supervisor` is the version that the VCM's supervisor
    /// runs, which the VCM main MCU answers for it.
    pub(super) fn handle(&mut self, frame: &Frame, supervisor: Option<SemVer>, at: Instant) {
        match self.state {
            NodeState::Off | NodeState::Asleep => {}
            NodeState::Application => {
                if frame.as_reset_request() == Some(self.id) {
                    if !self.refuses_reset {
                        self.reset(ResetCause::Other, at);
                    }
                } else if let Some(application) = &mut self.application
                    && let Some(answer) = application.answer(
                        frame,
                        supervisor,
                        &mut self.memory,
                        self.change_answer.as_deref(),
                    )
                {
                    match self.lost_answers.checked_sub(1) {
                        Some(left) => self.lost_answers = left,
                        None if self.answer_delay.is_zero() => self.sent.push((at, answer)),
                        None => self.delayed.push_back((at + self.answer_delay, answer)),
                    }
                }
            }
            NodeState::Wakeup => {
                if frame.is_catch(self.id) {
                    match self.lost_catches.checked_sub(1) {
                        Some(left) => self.lost_catches = left,
                        None => self.stop(NodeState::Bootloader),
                    }
                }
            }
            NodeState::Bootloader if self.block.is_some() => self.collect(frame, at),
            NodeState::Bootloader => self.command(frame, at),
        }
    }

    fn command(&mut self, frame: &Frame, at: Instant) {
        match frame.as_command(self.id) {
            Some(Ok(Command::Start)) => match self.validate() {
                Ok(version) => self.start(version, at),
                Err(_) => self.respond(Err(Error::InvalidImage), at),
            },
            Some(Ok(Command::Erase)) => {
                self.flash.fill(0xff);
                self.erases += 1;
                self.respond(Ok(()), at);
            }
            Some(Ok(Command::Program { offset, len, crc })) => {
                match check_program(offset, len, self.flash.len() as u32)
                    .and_then(|()| Block::new(offset, len as usize))
                {
                    Ok(block) => self.block = Some((block, crc)),
                    Err(error) => self.respond(Err(error), at),
                }
            }
            Some(Err(error)) => self.respond(Err(error), at),
            None => {}
        }
    }

    fn collect(&mut self, frame: &Frame, at: Instant) {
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
            self.respond(result, at);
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
            self.switch_off();
        }

        Ok(())
    }
}
