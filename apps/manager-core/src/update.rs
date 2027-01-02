//! Firmware update over the CAN bootloader, the programming device's side
//! of `boot-protocol`.
//!
//! The sequence is reset, catch, erase, program every block, start. The node checks
//! the image itself before it starts it, so a run that stops anywhere leaves
//! the node in its bootloader, and running the update again resumes it: the
//! catch step also finds a node that is already waiting in its bootloader.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use boot_protocol::image::{self, SoftwareCrc32};
use boot_protocol::{
    COMMAND_BASE_ID, Command, ERASE_KEY, EcuType, Error, ImageError, ImageHeader, MAX_BLOCK_LEN,
    NodeId, SUB_BLOCK_LEN, SemVer, SubBlock, UnknownEcu, checksum,
};
use tokio::time::Instant;

use crate::bus::{Bus, BusError, Frame};

/// Bytes per **Program block**: the largest block, which is a whole number
/// of double words, so every block offset stays aligned.
const BLOCK_LEN: usize = MAX_BLOCK_LEN;
const _: () = assert!(BLOCK_LEN.is_multiple_of(boot_protocol::PROGRAM_ALIGNMENT as usize));

/// Asks whether a node is in its bootloader: an **Erase flash** with the wrong
/// key. The bootloader refuses it and erases nothing, and an application ignores
/// it.
pub(crate) struct Probe;

impl Probe {
    const KEY: u32 = !ERASE_KEY;

    pub fn frame(node: NodeId) -> Frame {
        Frame::new(
            COMMAND_BASE_ID + u16::from(node.get()),
            &Self::KEY.to_be_bytes(),
        )
        .expect("a command identifier is a standard one")
    }

    /// The answer does not say which node it is from.
    pub fn is_answer(frame: &Frame) -> bool {
        frame.as_response() == Some(Err(Error::InvalidKey))
    }
}

/// A sealed application image, checked before anything is sent.
#[derive(Debug, Clone)]
pub struct Image {
    /// Shared, so that a clone is cheap.
    bytes: Arc<[u8]>,
    version: SemVer,
    ecu: Option<EcuType>,
    crc: u32,
}

/// Why a file is not an image the programmer will send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadImage {
    /// The bootloader would refuse it.
    Invalid(ImageError),
    /// It is for a type of ECU this version of the manager does not know.
    UnknownEcu(UnknownEcu),
}

impl fmt::Display for BadImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(ImageError::Missing) => f.write_str("no image header"),
            Self::Invalid(ImageError::Length) => {
                f.write_str("the image is not sealed or its length is wrong")
            }
            Self::Invalid(ImageError::Checksum) => f.write_str("the image does not match its CRC"),
            Self::UnknownEcu(UnknownEcu(code)) => {
                write!(f, "the image is for the unknown ECU type {code:#04x}")
            }
        }
    }
}

impl From<ImageError> for BadImage {
    fn from(error: ImageError) -> Self {
        Self::Invalid(error)
    }
}

impl From<UnknownEcu> for BadImage {
    fn from(error: UnknownEcu) -> Self {
        Self::UnknownEcu(error)
    }
}

impl Image {
    /// Takes the raw image the image tool writes (`can-echo.bin`). Refuses
    /// an image the bootloader would refuse after flashing: unsealed, cut
    /// short or corrupted. Also refuses one with an unknown ECU type, which
    /// the bootloader would start.
    pub fn new(bytes: Vec<u8>) -> Result<Self, BadImage> {
        let version = image::validate(&bytes, &mut SoftwareCrc32)?;
        let header = ImageHeader::read(&bytes).ok_or(ImageError::Missing)?;
        let ecu = header.ecu()?;

        Ok(Self {
            bytes: bytes.into(),
            version,
            ecu,
            crc: header.crc(),
        })
    }

    /// The type of ECU the image is for, `None` when it does not say.
    pub fn ecu(&self) -> Option<EcuType> {
        self.ecu
    }

    /// Refuses a node of another type than the image is for. An image that
    /// does not say which ECU it is for may go to any node. [`update`]
    /// checks this too.
    pub fn check_node(&self, node: NodeId) -> Result<(), UpdateError> {
        match self.ecu {
            Some(image) if node.ecu() != Some(image) => Err(UpdateError::WrongEcu { image, node }),
            _ => Ok(()),
        }
    }

    pub fn version(&self) -> SemVer {
        self.version
    }

    /// The CRC-32 in its header, which tells two builds of a version apart.
    pub fn crc(&self) -> u32 {
        self.crc
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The blocks to program, as offsets and data. Blocks that are all
    /// `0xff` are skipped: erased flash already holds them.
    fn blocks(&self) -> impl Iterator<Item = (u32, &[u8])> {
        self.bytes
            .chunks(BLOCK_LEN)
            .enumerate()
            .map(|(n, data)| ((n * BLOCK_LEN) as u32, data))
            .filter(|(_, data)| data.iter().any(|byte| *byte != 0xff))
    }
}

/// How long each step may take.
#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    /// Waiting for the node to answer from its bootloader.
    pub catch: Duration,
    /// Between two **Catch bootloader**. Several have to fit in the wait after
    /// a power-on, [`boot_protocol::POWER_ON_WINDOW_MS`].
    pub catch_interval: Duration,
    /// Between two reset requests, and between two probes.
    pub probe_interval: Duration,
    /// When to report [`Step::NoAnswer`]. The VCM shuts the car down before it
    /// resets, which takes up to 12 s.
    pub no_answer: Duration,
    /// **Erase flash** over the whole application region.
    pub erase: Duration,
    /// One **Program block**, from its command to the response.
    pub block: Duration,
    /// How long to wait for a refusal after **Start application**. A node
    /// with a valid image starts it without answering.
    pub start: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            catch: Duration::from_secs(60),
            catch_interval: Duration::from_millis(10),
            probe_interval: Duration::from_millis(100),
            no_answer: Duration::from_secs(15),
            // 252 pages of up to 40 ms each on the STM32G491 (RM0440 tERASE).
            erase: Duration::from_secs(15),
            block: Duration::from_secs(2),
            start: Duration::from_millis(300),
        }
    }
}

/// Where an update is, for progress reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Asking the application to reset, and probing for the node.
    Catching,
    /// The node has not answered for a while, so its application may ignore the
    /// reset request. The update keeps trying: a power-on leads through the
    /// bootloader.
    NoAnswer,
    /// The node answered from its bootloader. `wakeup` is what its wakeup
    /// frame reported, if the programmer saw one.
    Caught {
        wakeup: Option<Result<SemVer, ImageError>>,
    },
    Erasing,
    /// `done` of `total` bytes are programmed.
    Programming {
        done: usize,
        total: usize,
    },
    Starting,
    Done,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The image is for another type of ECU than the node. Nothing was sent.
    #[error(
        "the image is for ECU type {}, but the type of node {} is {}",
        .image.name(),
        .node.get(),
        .node.ecu().map_or("not known", EcuType::name),
    )]
    WrongEcu { image: EcuType, node: NodeId },
    #[error(transparent)]
    Bus(#[from] BusError),
    #[error(
        "node {0} did not answer from its bootloader. It may refuse to reset: take the car out of \
         ready mode, with the contactors open. An application that ignores the request is caught at \
         a power-on, see \"Rescuing a node\" on the bootloader wiki page"
    )]
    NotCaught(u8),
    #[error("no response to {0}")]
    NoResponse(&'static str),
    #[error("{command} refused: {error:?}")]
    Refused { command: &'static str, error: Error },
}

/// How to catch an ECU whose application ignores the reset request, at a
/// power-on. Most ECUs stay on while an update is tried. The VCM holds its supply
/// while the supervisor is updated, and traffic on Aphid-CAN keeps a BMS and the
/// display awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rescue {
    /// It switches off with the key, also while the update is tried.
    TurnKeyOffAndOn,
    /// Stop first. The ECU is caught when the key is turned to RUN after a new
    /// try has begun.
    RetryAndTurnKeyOn,
    /// Stop first. A new try wakes the ECU with the key off.
    RetryWithKeyOff,
}

impl Rescue {
    pub fn of(node: NodeId) -> Self {
        match node.ecu() {
            Some(EcuType::VcmMain) => Self::TurnKeyOffAndOn,
            Some(EcuType::VcmSupervisor) => Self::RetryAndTurnKeyOn,
            Some(EcuType::Bms | EcuType::Display) | None => Self::RetryWithKeyOff,
        }
    }

    /// What to do, as sentences. `stop` and `retry` say how in this program, such
    /// as "stop this" and "Run the same command again".
    pub fn advice(self, stop: &str, retry: &str) -> String {
        match self {
            Self::TurnKeyOffAndOn => "If the ECU ignores the request, turn the key off, wait 20 s \
                 and turn it to RUN. This keeps trying."
                .into(),
            Self::RetryAndTurnKeyOn => format!(
                "If the ECU ignores the request, {stop}, turn the key off and wait 20 s. {retry} \
                 and then turn the key to RUN."
            ),
            Self::RetryWithKeyOff => format!(
                "If the ECU ignores the request, {stop}, turn the key off and wait 20 s. {retry} \
                 with the key still off. It wakes the ECU."
            ),
        }
    }
}

/// Flashes `image` into `node` and starts it. Sends nothing if the image is
/// for another type of ECU. On any other error the node is left in its
/// bootloader, or in its old application if the catch failed, and running the
/// update again starts over.
pub async fn update<B: Bus>(
    bus: &mut B,
    node: NodeId,
    image: &Image,
    timeouts: &Timeouts,
    mut progress: impl FnMut(Step),
) -> Result<(), UpdateError> {
    image.check_node(node)?;

    progress(Step::Catching);
    let wakeup = catch(bus, node, timeouts, &mut progress).await?;
    progress(Step::Caught { wakeup });

    progress(Step::Erasing);
    command(bus, node, &Command::Erase, "Erase flash", timeouts.erase).await?;

    let total = image.len();
    progress(Step::Programming { done: 0, total });
    for (offset, data) in image.blocks() {
        program(bus, node, offset, data, timeouts.block).await?;
        progress(Step::Programming {
            done: offset as usize + data.len(),
            total,
        });
    }

    progress(Step::Starting);
    start(bus, node, timeouts.start).await?;
    progress(Step::Done);

    Ok(())
}

/// Finds the node in its bootloader, or gets it there. The programmer cannot
/// know which of these it takes, so it sends all three over and over:
///
/// - **Reset request**, for an application. One that refuses it forgets it,
///   and a bootloader ignores it.
/// - **Catch bootloader**, for a node that has just reset. It does not wait for
///   the wakeup frame, which is sent only once and can get lost.
/// - The probe, which a node answers once it takes commands.
async fn catch<B: Bus>(
    bus: &mut B,
    node: NodeId,
    timeouts: &Timeouts,
    progress: &mut impl FnMut(Step),
) -> Result<Option<Result<SemVer, ImageError>>, UpdateError> {
    let begin = Instant::now();
    let deadline = begin + timeouts.catch;
    let mut no_answer = Some(begin + timeouts.no_answer);
    let mut next_probe = begin;
    let mut wakeup = None;

    let catch = Frame::catch(node);
    let with_probe = [catch, Frame::reset_request(node), Probe::frame(node)];

    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(UpdateError::NotCaught(node.get()));
        }
        if no_answer.is_some_and(|at| now >= at) {
            no_answer = None;
            progress(Step::NoAnswer);
        }

        let frames = if now >= next_probe {
            next_probe = now + timeouts.probe_interval;
            &with_probe[..]
        } else {
            &with_probe[..1]
        };
        let listen_until = (now + timeouts.catch_interval).min(deadline);
        bus.send_until(listen_until, frames).await?;

        while let Some(frame) = bus.receive_until(listen_until).await? {
            if let Some((sender, image)) = frame.as_wakeup()
                && sender == node
            {
                wakeup = Some(image);
            }

            if Probe::is_answer(&frame) {
                drop_late_answers(bus, timeouts.probe_interval).await?;
                return Ok(wakeup);
            }
        }
    }
}

/// Waits until no response has come for `quiet`. When the node was the only
/// other one on the bus, the interface held several probes until it came up,
/// and it answers each of them. The next command must not take such an answer
/// for its own.
async fn drop_late_answers<B: Bus>(bus: &mut B, quiet: Duration) -> Result<(), BusError> {
    let mut quiet_at = Instant::now() + quiet;
    while let Some(frame) = bus.receive_until(quiet_at).await? {
        if frame.as_response().is_some() {
            quiet_at = Instant::now() + quiet;
        }
    }
    Ok(())
}

async fn program<B: Bus>(
    bus: &mut B,
    node: NodeId,
    offset: u32,
    data: &[u8],
    timeout: Duration,
) -> Result<(), UpdateError> {
    let deadline = Instant::now() + timeout;
    let command = Command::Program {
        offset,
        len: data.len() as u16,
        crc: checksum(data),
    };
    let mut frames = vec![Frame::command(node, &command)];
    frames.extend(
        data.chunks(SUB_BLOCK_LEN)
            .enumerate()
            .map(|(index, chunk)| {
                let sub_block = SubBlock::new(index as u8, chunk).expect("one to seven bytes");
                Frame::block_data(node, &sub_block)
            }),
    );
    bus.send_until(deadline, &frames).await?;

    response(bus, deadline, "Program block").await
}

/// **Start application**: silence means the node started the image.
async fn start<B: Bus>(bus: &mut B, node: NodeId, timeout: Duration) -> Result<(), UpdateError> {
    let deadline = Instant::now() + timeout;
    bus.send(&[Frame::command(node, &Command::Start)]).await?;

    match response(bus, deadline, "Start application").await {
        Err(UpdateError::NoResponse(_)) | Ok(()) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn command<B: Bus>(
    bus: &mut B,
    node: NodeId,
    command: &Command,
    name: &'static str,
    timeout: Duration,
) -> Result<(), UpdateError> {
    let deadline = Instant::now() + timeout;
    bus.send(&[Frame::command(node, command)]).await?;

    response(bus, deadline, name).await
}

/// Waits for the next **Command response**, ignoring every other frame.
async fn response<B: Bus>(
    bus: &mut B,
    deadline: Instant,
    command: &'static str,
) -> Result<(), UpdateError> {
    while let Some(frame) = bus.receive_until(deadline).await? {
        match frame.as_response() {
            Some(Ok(())) => return Ok(()),
            Some(Err(error)) => return Err(UpdateError::Refused { command, error }),
            None => {}
        }
    }

    Err(UpdateError::NoResponse(command))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::simulation::{Node, NodeState, SimulatedBus};
    use boot_protocol::image::{HEADER_OFFSET, MIN_IMAGE_LEN};

    const NODE: NodeId = NodeId::MASTER;

    const VERSION: SemVer = SemVer {
        major: 2,
        minor: 1,
        patch: 0,
    };

    /// A sealed image of `len` bytes, with a run of erased bytes in the
    /// middle that the programmer can skip.
    pub(crate) fn image(len: usize) -> Image {
        image_for(NODE.ecu(), len)
    }

    fn image_for(ecu: Option<EcuType>, len: usize) -> Image {
        let mut bytes: Vec<u8> = (0..len).map(|n| (n * 13 + 1) as u8).collect();
        bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(VERSION, ecu).to_bytes());
        if len > 3 * BLOCK_LEN {
            bytes[BLOCK_LEN..2 * BLOCK_LEN].fill(0xff);
        }
        image::seal(&mut bytes).unwrap();
        Image::new(bytes).unwrap()
    }

    /// A bus with one node, and something else that acknowledges.
    fn bus(node: Node) -> SimulatedBus {
        let mut bus = alone(node);
        bus.acknowledge_always();
        bus
    }

    fn alone(node: Node) -> SimulatedBus {
        SimulatedBus::new([node])
    }

    /// A node without an application that has just been switched on.
    fn blank(id: NodeId) -> Node {
        let mut node = Node::blank(id);
        node.power_on();
        node
    }

    fn off() -> Node {
        let mut node = Node::blank(NODE);
        node.switch_off();
        node
    }

    fn node(bus: &mut SimulatedBus) -> &mut Node {
        bus.node_mut(NODE).unwrap()
    }

    async fn run(bus: &mut SimulatedBus, image: &Image) -> (Result<(), UpdateError>, Vec<Step>) {
        let mut steps = Vec::new();
        let result = update(bus, NODE, image, &Timeouts::default(), |step| {
            steps.push(step)
        })
        .await;
        (result, steps)
    }

    #[tokio::test(start_paused = true)]
    async fn updates_a_node_that_just_reset() {
        let image = image(8000);
        let mut bus = bus(blank(NODE));

        let (result, steps) = run(&mut bus, &image).await;

        result.unwrap();
        assert_eq!(node(&mut bus).running(), Some(VERSION));
        assert_eq!(&node(&mut bus).flash()[..image.len()], &image.bytes[..]);
        assert!(steps.contains(&Step::Caught {
            wakeup: Some(Err(ImageError::Missing))
        }));
        assert_eq!(steps.last(), Some(&Step::Done));
    }

    /// An application that ignores the reset request can only be replaced after
    /// a power-on, which leaves 50 ms. The power-on may come at any time
    /// between two frames of the programmer.
    async fn catch_at_a_power_on(lose_wakeup: bool) {
        for ms in 0..110 {
            let mut bus = bus(blank(NODE));
            node(&mut bus).install(&image_with_version(VERSION, 4000));
            node(&mut bus).power_on();
            node(&mut bus).let_window_close();
            node(&mut bus).refuse_reset();
            node(&mut bus).lose_wakeup(lose_wakeup);
            bus.forget_heard();
            let now = Instant::now();
            node(&mut bus).switch_off_and_on(
                now + Duration::from_secs(18),
                now + Duration::from_millis(20_000 + ms),
            );

            let (result, steps) = run(&mut bus, &image(4000)).await;

            result.unwrap_or_else(|error| panic!("after {ms} ms: {error}"));
            assert_eq!(steps[..2], [Step::Catching, Step::NoAnswer]);
            let wakeup = (!lose_wakeup).then_some(Ok(VERSION));
            assert_eq!(steps[2], Step::Caught { wakeup });
            assert_eq!(node(&mut bus).erases(), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn catches_a_node_that_ignores_the_request_at_a_power_on() {
        catch_at_a_power_on(false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn catches_a_node_at_a_power_on_when_its_wakeup_is_lost() {
        catch_at_a_power_on(true).await;
    }

    /// Nobody acknowledges while the node is off, so the interface fills up and
    /// then hands the node everything at once.
    #[tokio::test(start_paused = true)]
    async fn catches_a_node_that_is_alone_on_the_bus() {
        let mut bus = alone(blank(NODE));
        node(&mut bus).install(&image_with_version(VERSION, 4000));
        let now = Instant::now();
        node(&mut bus).switch_off_and_on(now, now + Duration::from_secs(20));

        run(&mut bus, &image(4000)).await.0.unwrap();

        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_when_nobody_acknowledges() {
        let mut bus = alone(off());
        let begin = Instant::now();

        let (result, _) = run(&mut bus, &image(4000)).await;

        assert!(matches!(result, Err(UpdateError::NotCaught(0))));
        assert_eq!(begin.elapsed().as_secs(), 60);
    }

    /// The same as above, when the node loses its supply in the middle of a
    /// block.
    #[tokio::test(start_paused = true)]
    async fn reports_a_node_that_goes_away_alone_on_the_bus() {
        let mut bus = alone(blank(NODE));
        node(&mut bus).lose_power_after_blocks(1);

        let (result, _) = run(&mut bus, &image(8000)).await;

        assert!(matches!(
            result,
            Err(UpdateError::NoResponse("Program block"))
        ));
    }

    /// The node sends one wakeup frame per reset, so the programmer cannot
    /// wait for another one when its catch is lost.
    #[tokio::test(start_paused = true)]
    async fn repeats_a_lost_catch() {
        let mut bus = bus(blank(NODE));
        node(&mut bus).lose_catches(2);

        run(&mut bus, &image(4000)).await.0.unwrap();

        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    /// The node replaces an older image, and reports its version on wakeup.
    #[tokio::test(start_paused = true)]
    async fn reports_the_old_version_when_caught() {
        let old = SemVer {
            major: 1,
            minor: 0,
            patch: 0,
        };
        let mut bus = bus(blank(NODE));
        node(&mut bus).install(&image_with_version(old, 4000));
        node(&mut bus).power_on();

        let (result, steps) = run(&mut bus, &image(4000)).await;

        result.unwrap();
        assert!(steps.contains(&Step::Caught {
            wakeup: Some(Ok(old))
        }));
        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    fn image_with_version(version: SemVer, len: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; len];
        bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(version, NODE.ecu()).to_bytes());
        image::seal(&mut bytes).unwrap();
        bytes
    }

    #[tokio::test(start_paused = true)]
    async fn skips_erased_blocks() {
        let image = image(5 * BLOCK_LEN);
        let mut bus = bus(blank(NODE));

        run(&mut bus, &image).await.0.unwrap();

        assert_eq!(node(&mut bus).blocks_written(), 4);
        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    /// An update cut off partway leaves the node in its bootloader. The next
    /// run finds it there without a reset and finishes the job.
    #[tokio::test(start_paused = true)]
    async fn resumes_after_an_interrupted_update() {
        let image = image(10_000);
        let mut bus = bus(blank(NODE));
        node(&mut bus).lose_power_after_blocks(2);

        let (result, _) = run(&mut bus, &image).await;
        assert!(matches!(
            result,
            Err(UpdateError::NoResponse("Program block"))
        ));

        node(&mut bus).power_on();
        assert_eq!(node(&mut bus).wakeup(), Some(Err(ImageError::Checksum)));
        assert_eq!(node(&mut bus).state(), NodeState::Bootloader);
        bus.forget_heard();

        let (result, steps) = run(&mut bus, &image).await;

        result.unwrap();
        assert!(steps.contains(&Step::Caught { wakeup: None }));
        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    /// The usual update: the application runs, and nobody touches the node.
    #[tokio::test(start_paused = true)]
    async fn resets_a_running_application() {
        let old = SemVer {
            major: 1,
            minor: 0,
            patch: 0,
        };
        let mut bus = bus(blank(NODE));
        node(&mut bus).install(&image_with_version(old, 4000));
        node(&mut bus).power_on();
        node(&mut bus).let_window_close();
        bus.forget_heard();
        assert_eq!(node(&mut bus).running(), Some(old));

        let (result, steps) = run(&mut bus, &image(4000)).await;

        result.unwrap();
        assert!(steps.contains(&Step::Caught {
            wakeup: Some(Ok(old))
        }));
        assert_eq!(node(&mut bus).running(), Some(VERSION));
    }

    /// Nothing is erased in a node that refuses to reset, and it keeps
    /// running.
    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_node_that_refuses_to_reset() {
        let mut bus = bus(Node::new(NODE, VERSION));
        node(&mut bus).refuse_reset();

        let (result, _) = run(&mut bus, &image(4000)).await;

        assert!(matches!(result, Err(UpdateError::NotCaught(0))));
        assert_eq!(node(&mut bus).erases(), 0);
        assert_eq!(node(&mut bus).state(), NodeState::Application);
    }

    #[tokio::test(start_paused = true)]
    async fn reports_a_refused_start() {
        let mut bus = bus(blank(NODE));
        node(&mut bus).corrupt_writes();

        let (result, _) = run(&mut bus, &image(4000)).await;

        assert!(matches!(
            result,
            Err(UpdateError::Refused {
                command: "Start application",
                error: Error::InvalidImage
            })
        ));
        assert_eq!(node(&mut bus).state(), NodeState::Bootloader);
    }

    #[tokio::test(start_paused = true)]
    async fn reports_a_refused_block() {
        let mut bus = bus(blank(NODE));
        node(&mut bus).fail_writes();

        let (result, _) = run(&mut bus, &image(4000)).await;

        assert!(matches!(
            result,
            Err(UpdateError::Refused {
                command: "Program block",
                error: Error::Program
            })
        ));
    }

    #[test]
    fn refuses_an_unsealed_image() {
        let mut bytes = vec![0u8; 4000];
        bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(VERSION, None).to_bytes());

        assert_eq!(
            Image::new(bytes).unwrap_err(),
            BadImage::Invalid(ImageError::Length)
        );
    }

    #[test]
    fn refuses_an_image_without_a_header() {
        assert_eq!(
            Image::new(vec![0xff; 4000]).unwrap_err(),
            BadImage::Invalid(ImageError::Missing)
        );
    }

    #[test]
    fn refuses_an_image_with_an_unknown_ecu_type() {
        let mut bytes = image_with_version(VERSION, 4000);
        bytes[MIN_IMAGE_LEN - 1] = 0xfe;
        image::seal(&mut bytes).unwrap();

        assert_eq!(
            Image::new(bytes).unwrap_err(),
            BadImage::UnknownEcu(UnknownEcu(0xfe))
        );
    }

    /// Every image against every address a node can have. An address without
    /// an ECU takes no typed image either.
    #[tokio::test(start_paused = true)]
    async fn sends_nothing_to_another_type_of_ecu() {
        for (ecu, own) in [
            (EcuType::VcmMain, &[0][..]),
            (EcuType::VcmSupervisor, &[4]),
            (EcuType::Bms, &[1, 2]),
            (EcuType::Display, &[3]),
        ] {
            let image = image_for(Some(ecu), 4000);

            for id in 0..15 {
                let node = NodeId::new(id).unwrap();
                let mut bus = bus(blank(node));
                let result = update(&mut bus, node, &image, &Timeouts::default(), |_| {}).await;

                if own.contains(&id) {
                    result.unwrap();
                    assert_eq!(bus.node(node).unwrap().running(), Some(VERSION));
                } else {
                    assert!(
                        matches!(result, Err(UpdateError::WrongEcu { .. })),
                        "{ecu:?} on node {id}"
                    );
                    assert_eq!(bus.sent(), 0);
                }
            }
        }
    }

    /// Such as `can-echo`.
    #[tokio::test(start_paused = true)]
    async fn an_image_without_an_ecu_type_goes_to_any_node() {
        let image = image_for(None, 4000);

        for id in 0..15 {
            let node = NodeId::new(id).unwrap();
            let mut bus = bus(blank(node));

            update(&mut bus, node, &image, &Timeouts::default(), |_| {})
                .await
                .unwrap();

            assert_eq!(bus.node(node).unwrap().running(), Some(VERSION));
        }
    }

    #[test]
    fn blocks_are_aligned_and_cover_the_image() {
        let image = image(BLOCK_LEN * 2 + 100);
        let blocks: Vec<_> = image.blocks().collect();

        assert_eq!(blocks.len(), 3);
        assert!(blocks.iter().all(|(offset, _)| offset % 8 == 0));
        assert_eq!(blocks.last().unwrap().1.len(), 100);
    }
}
