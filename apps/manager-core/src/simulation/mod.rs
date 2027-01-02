//! The ECUs of the car without hardware, for trying the manager and for its
//! tests.
//!
//! The car is parked with the key on. Its ECUs answer a scan, parameter
//! requests and a firmware update, and send a few of their messages. They do
//! not simulate driving.
//!
//! The nodes keep time with tokio's clock. They catch up whenever a frame goes
//! to the bus or is taken from it.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker, ready};

use boot_protocol::{NodeId, SemVer};
use can_usb_host::TimedEvent;
use can_usb_protocol::{BusEvent, FrameId};
use tokio::time::{Instant, Sleep, sleep_until};

use crate::bus::{Bus, BusError, Frame};
use crate::session::{ConnectError, End, Interface, Session, Source};

mod application;
mod memory;
mod node;

pub use node::{Node, NodeState};

/// Frames the CAN/USB interface holds while nobody acknowledges.
const HELD_FRAMES: usize = 64;

/// Aphid-CAN with simulated ECUs on it. Frames reach them at once.
///
/// The supervisor is behind the VCM main MCU, as in the car: it is only reached
/// while the main MCU runs its application. Without a main MCU on the bus it is
/// connected directly.
pub struct SimulatedBus {
    nodes: Vec<Node>,
    /// What the nodes have sent and nobody has received yet.
    heard: VecDeque<(Instant, Frame)>,
    /// Frames that wait for a node to acknowledge them.
    held: VecDeque<Frame>,
    always_acknowledged: bool,
    sent: usize,
}

impl SimulatedBus {
    pub fn new(nodes: impl IntoIterator<Item = Node>) -> Self {
        Self {
            nodes: nodes.into_iter().collect(),
            heard: VecDeque::new(),
            held: VecDeque::new(),
            always_acknowledged: false,
            sent: 0,
        }
    }

    /// The whole car, with `version` in every ECU.
    pub fn car(version: SemVer) -> Self {
        Self::new(
            [
                NodeId::VCM,
                NodeId::FRONT_BMS,
                NodeId::REAR_BMS,
                NodeId::DISPLAY,
                NodeId::VCM_SUPERVISOR,
            ]
            .map(|id| Node::new(id, version)),
        )
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id() == id)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|node| node.id() == id)
    }

    /// Puts `node` on the bus, in the place of one with the same ID.
    pub fn insert(&mut self, node: Node) {
        self.remove(node.id());
        self.nodes.push(node);
    }

    pub fn remove(&mut self, id: NodeId) {
        self.nodes.retain(|node| node.id() != id);
    }

    /// Adds something silent that acknowledges every frame. Without it the
    /// interface holds the frames while no node has power, and takes no more
    /// when it is full.
    pub fn acknowledge_always(&mut self) {
        self.always_acknowledged = true;
    }

    /// How many frames the manager has sent.
    pub fn sent(&self) -> usize {
        self.sent
    }

    /// Forgets what the nodes have sent until now, as when an interface is
    /// opened.
    pub fn forget_heard(&mut self) {
        self.advance();
        self.heard.clear();
    }

    /// Whether `id` and the manager hear each other.
    fn is_reached(&self, id: NodeId) -> bool {
        id != NodeId::VCM_SUPERVISOR
            || self
                .node(NodeId::VCM)
                .is_none_or(|main| main.running().is_some())
    }

    fn is_acknowledged(&self) -> bool {
        self.always_acknowledged
            || self
                .nodes
                .iter()
                .any(|node| node.is_powered() && self.is_reached(node.id()))
    }

    /// When a node next does something on its own.
    fn next_change(&self) -> Option<Instant> {
        self.nodes.iter().filter_map(Node::next_change).min()
    }

    /// Lets the nodes do what they have done on their own until now.
    fn advance(&mut self) {
        let now = Instant::now();
        // Also for a node that the program has changed since.
        self.exchange(now);
        while let Some(at) = self.next_change()
            && at <= now
        {
            for node in &mut self.nodes {
                if node.next_change() == Some(at) {
                    node.run(at);
                }
            }
            self.exchange(at);
        }
    }

    /// Takes what the nodes have sent, and gives them what the interface held.
    fn exchange(&mut self, at: Instant) {
        self.collect();
        if !self.held.is_empty() && self.is_acknowledged() {
            for frame in std::mem::take(&mut self.held) {
                self.deliver(&frame, at);
            }
        }
    }

    fn collect(&mut self) {
        let supervisor_is_heard = self.is_reached(NodeId::VCM_SUPERVISOR);
        for node in &mut self.nodes {
            let sent = node.take_sent();
            if node.id() != NodeId::VCM_SUPERVISOR || supervisor_is_heard {
                self.heard.extend(sent);
            }
        }
    }

    fn deliver(&mut self, frame: &Frame, at: Instant) {
        let supervisor_hears = self.is_reached(NodeId::VCM_SUPERVISOR);
        let supervisor = self.node(NodeId::VCM_SUPERVISOR).and_then(Node::running);
        for node in &mut self.nodes {
            if node.id() != NodeId::VCM_SUPERVISOR || supervisor_hears {
                node.handle(frame, supervisor, at);
            }
        }
        self.collect();
    }

    /// Takes a frame from the manager, unless the interface is full.
    fn take(&mut self, frame: &Frame) -> bool {
        self.advance();
        let now = Instant::now();
        for node in &mut self.nodes {
            node.wake_by(frame, now);
        }
        self.exchange(now);

        if self.is_acknowledged() {
            self.deliver(frame, now);
        } else if self.held.len() < HELD_FRAMES {
            self.held.push_back(*frame);
        } else {
            return false;
        }
        self.sent += 1;
        true
    }

    fn next_frame(&mut self) -> Option<(Instant, Frame)> {
        self.advance();
        self.heard.pop_front()
    }

    /// Waits until a node does something on its own.
    async fn change(&self) {
        match self.next_change() {
            Some(at) => sleep_until(at).await,
            None => std::future::pending().await,
        }
    }
}

impl Bus for SimulatedBus {
    async fn send(&mut self, frames: &[Frame]) -> Result<(), BusError> {
        for frame in frames {
            while !self.take(frame) {
                self.change().await;
            }
        }
        Ok(())
    }

    async fn receive(&mut self) -> Result<Frame, BusError> {
        loop {
            if let Some((_, frame)) = self.next_frame() {
                return Ok(frame);
            }
            self.change().await;
        }
    }
}

/// A [`SimulatedBus`] behind a simulated CAN/USB interface.
///
/// A clone is the same bus. A program keeps one to change the car while a
/// session uses another.
#[derive(Clone)]
pub struct Simulation(Arc<Mutex<Simulated>>);

struct Simulated {
    bus: SimulatedBus,
    /// Events of the interface itself, on top of the frames of the nodes.
    events: VecDeque<BusEvent>,
    unplugged: bool,
    begin: Instant,
    /// Wakes the session after a change from outside.
    waker: Option<Waker>,
}

impl Simulation {
    pub fn new(bus: SimulatedBus) -> Self {
        Self(Arc::new(Mutex::new(Simulated {
            bus,
            events: VecDeque::new(),
            unplugged: false,
            begin: Instant::now(),
            waker: None,
        })))
    }

    /// The version in every ECU of the car of [`Simulation::default`].
    pub const VERSION: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };

    fn simulated(&self) -> MutexGuard<'_, Simulated> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at the bus, or changes something on it.
    pub fn with_bus<T>(&self, look: impl FnOnce(&mut SimulatedBus) -> T) -> T {
        let mut simulated = self.simulated();
        let result = look(&mut simulated.bus);
        simulated.wake();
        result
    }

    /// Reports an event of the interface, such as a bus error.
    pub fn report(&self, events: impl IntoIterator<Item = BusEvent>) {
        let mut simulated = self.simulated();
        simulated.events.extend(events);
        simulated.wake();
    }

    /// Unplugs the interface, which ends the session.
    pub fn unplug(&self) {
        let mut simulated = self.simulated();
        simulated.unplugged = true;
        simulated.wake();
    }

    /// Plugs the interface in. It starts without what happened before.
    fn plug_in(&self) {
        let mut simulated = self.simulated();
        simulated.unplugged = false;
        simulated.events.clear();
        simulated.bus.forget_heard();
    }

    /// Whether there is another clone, such as in a session.
    pub fn is_shared(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }

    /// The side of a session.
    pub(crate) fn interface(&self) -> SimulatedInterface {
        SimulatedInterface {
            simulation: self.clone(),
            timer: None,
        }
    }
}

/// The car that both programs offer to their user.
impl Default for Simulation {
    fn default() -> Self {
        Self::new(SimulatedBus::car(Self::VERSION))
    }
}

impl Session {
    /// A session with a simulated car. Its [`Source`] says that it is
    /// simulated.
    pub async fn simulate(simulation: &Simulation) -> Result<Self, ConnectError> {
        simulation.plug_in();
        let interface = simulation.interface();
        Self::open(async move || Ok((interface, Source::Simulated))).await
    }
}

impl Simulated {
    fn wake(&mut self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }

    fn event(&self, at: Instant, event: impl FnOnce(u32) -> BusEvent) -> TimedEvent {
        let time_us = at.saturating_duration_since(self.begin).as_micros() as u64;
        TimedEvent {
            time_us,
            event: event(time_us as u32),
        }
    }

    fn next_event(&mut self) -> Option<TimedEvent> {
        if let Some(event) = self.events.pop_front() {
            return Some(self.event(Instant::now(), |_| event));
        }

        let (at, frame) = self.bus.next_frame()?;
        let frame = can_usb_protocol::Frame::new(frame.id(), frame.data())
            .expect("the nodes send standard frames");
        Some(self.event(at, |timestamp_us| BusEvent::Frame {
            timestamp_us,
            frame,
        }))
    }

    /// `result` if there is one. Otherwise a change from outside wakes `cx`.
    fn ready<T>(&mut self, result: Option<T>, cx: &mut Context<'_>) -> Poll<Result<T, End>> {
        if self.unplugged {
            return Poll::Ready(Err(End::Unplugged));
        }
        match result {
            Some(result) => Poll::Ready(Ok(result)),
            None => {
                self.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// A [`Simulation`] as the [`Interface`] of a session.
pub(crate) struct SimulatedInterface {
    simulation: Simulation,
    /// Runs until a node does something on its own.
    timer: Option<Pin<Box<Sleep>>>,
}

impl Interface for SimulatedInterface {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Result<TimedEvent, End>> {
        loop {
            let next_change = {
                let mut simulated = self.simulation.simulated();
                let event = simulated.next_event();
                if let Poll::Ready(result) = simulated.ready(event, cx) {
                    return Poll::Ready(result);
                }
                simulated.bus.next_change()
            };
            let Some(at) = next_change else {
                return Poll::Pending;
            };

            let timer = self.timer.get_or_insert_with(|| Box::pin(sleep_until(at)));
            timer.as_mut().reset(at);
            ready!(timer.as_mut().poll(cx));
        }
    }

    /// A full interface has room again when a node wakes up, and
    /// [`poll_event`](Self::poll_event) waits for that.
    fn poll_send(
        &mut self,
        frame: &can_usb_protocol::Frame,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), End>> {
        let FrameId::Standard(id) = frame.id() else {
            return Poll::Ready(Ok(()));
        };
        let frame = Frame::new(id, frame.data()).expect("a standard frame");

        let mut simulated = self.simulation.simulated();
        let taken = simulated.bus.take(&frame).then_some(());
        simulated.ready(taken, cx)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), End>> {
        self.simulation.simulated().ready(Some(()), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Image, Timeouts, UpdateError, update};
    use aphid_can::Message;
    use boot_protocol::image::{self, HEADER_OFFSET, MIN_IMAGE_LEN};
    use boot_protocol::{EcuType, ImageHeader};
    use parameters::{Answer, ParameterId, Refusal, Request};
    use std::collections::HashMap;
    use std::time::Duration;
    use tokio::time::{sleep, timeout};
    use vcm_control::settings::TABLE;

    const OLD: SemVer = version(1);
    const NEW: SemVer = version(2);
    const ANSWER_TIME: Duration = Duration::from_millis(50);
    /// The shape of the pedal map, which may be written at any time.
    const SHAPE: ParameterId = ParameterId::new(15);
    const ODOMETER: ParameterId = ParameterId::new(26);

    const fn version(minor: u8) -> SemVer {
        SemVer {
            major: 1,
            minor,
            patch: 0,
        }
    }

    fn new_image(ecu: EcuType) -> Image {
        let mut bytes = vec![0; 4000];
        bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(NEW, Some(ecu)).to_bytes());
        image::seal(&mut bytes).unwrap();
        Image::new(bytes).unwrap()
    }

    /// The answer to `request`, or `None` when the node stays silent.
    async fn ask(bus: &mut impl Bus, node: NodeId, request: Request) -> Option<Answer> {
        let frame = request.to_frame(node);
        let frame = Frame::new(frame.id, &frame.data).unwrap();
        timeout(ANSWER_TIME, async {
            bus.send(&[frame]).await.unwrap();
            loop {
                let frame = bus.receive().await.unwrap();
                let Ok(data) = frame.data().try_into() else {
                    continue;
                };
                let frame = parameters::Frame {
                    id: frame.id(),
                    data,
                };
                if let Ok((sender, answer)) = Answer::from_frame(&frame) {
                    assert_eq!(sender, node);
                    return answer;
                }
            }
        })
        .await
        .ok()
    }

    async fn version_of(bus: &mut impl Bus, node: NodeId) -> Option<SemVer> {
        match ask(bus, node, Request::FirmwareVersion).await? {
            Answer::FirmwareVersion(version) => Some(version),
            answer => panic!("{answer:?}"),
        }
    }

    async fn read(bus: &mut impl Bus, id: ParameterId) -> u32 {
        match ask(bus, NodeId::VCM, Request::Read(id)).await {
            Some(Answer::Read { bits, .. }) => bits,
            answer => panic!("{answer:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn every_ecu_of_the_car_tells_its_version() {
        let mut bus = SimulatedBus::car(OLD);
        bus.insert(Node::new(NodeId::REAR_BMS, NEW));
        bus.insert(Node::blank(NodeId::DISPLAY));
        let found = [
            (NodeId::VCM, Some(OLD)),
            (NodeId::FRONT_BMS, Some(OLD)),
            (NodeId::REAR_BMS, Some(NEW)),
            // In its bootloader.
            (NodeId::DISPLAY, None),
            (NodeId::VCM_SUPERVISOR, Some(OLD)),
        ];

        for (node, version) in found {
            assert_eq!(version_of(&mut bus, node).await, version, "{node:?}");
        }

        // The main MCU answers for the supervisor, while that runs.
        bus.node_mut(NodeId::VCM_SUPERVISOR).unwrap().switch_off();
        assert_eq!(version_of(&mut bus, NodeId::VCM_SUPERVISOR).await, None);
        bus.remove(NodeId::FRONT_BMS);
        assert_eq!(version_of(&mut bus, NodeId::FRONT_BMS).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_changes_the_version() {
        let mut bus = SimulatedBus::car(OLD);

        for node in [
            NodeId::VCM_SUPERVISOR,
            NodeId::VCM,
            NodeId::FRONT_BMS,
            NodeId::REAR_BMS,
            NodeId::DISPLAY,
        ] {
            let image = new_image(node.ecu().unwrap());
            update(&mut bus, node, &image, &Timeouts::default(), |_| {})
                .await
                .unwrap();
            assert_eq!(version_of(&mut bus, node).await, Some(NEW), "{node:?}");
        }
    }

    /// Its frames go through the main MCU, which has to run for that.
    #[tokio::test(start_paused = true)]
    async fn the_supervisor_is_out_of_reach_without_the_main_mcu() {
        let mut bus = SimulatedBus::car(OLD);
        bus.insert(Node::blank(NodeId::VCM));
        let image = new_image(EcuType::VcmSupervisor);
        let node = NodeId::VCM_SUPERVISOR;

        let result = update(&mut bus, node, &image, &Timeouts::default(), |_| {}).await;

        assert!(matches!(result, Err(UpdateError::NotCaught(4))));
        assert_eq!(bus.node(node).unwrap().running(), Some(OLD));
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_saved_parameter_survives_a_reset() {
        let mut bus = SimulatedBus::car(OLD);
        let default = read(&mut bus, SHAPE).await;
        let write = Request::Write {
            id: SHAPE,
            bits: default + 1,
        };

        for (save, expected) in [(false, default), (true, default + 1)] {
            let written = ask(&mut bus, NodeId::VCM, write).await;
            assert!(matches!(written, Some(Answer::Written { .. })));
            assert_eq!(read(&mut bus, SHAPE).await, default + 1);
            if save {
                let saved = ask(&mut bus, NodeId::VCM, Request::Save).await;
                assert_eq!(saved, Some(Answer::Saved));
            }

            bus.node_mut(NodeId::VCM).unwrap().power_on();
            sleep(Duration::from_secs(1)).await;
            assert_eq!(read(&mut bus, SHAPE).await, expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_vcm_answers_with_its_own_table() {
        let mut bus = SimulatedBus::car(OLD);

        for parameter in TABLE.parameters() {
            read(&mut bus, parameter.id).await;
        }
        let info = ask(&mut bus, NodeId::VCM, Request::Info).await;
        assert!(
            matches!(info, Some(Answer::Info(info)) if info.fingerprint == TABLE.fingerprint())
        );

        let odometer = Request::Write {
            id: ODOMETER,
            bits: 1234,
        };
        ask(&mut bus, NodeId::VCM, odometer).await.unwrap();
        assert_eq!(read(&mut bus, ODOMETER).await, 1234);
    }

    #[tokio::test(start_paused = true)]
    async fn an_ecu_without_parameters_knows_none() {
        let mut bus = SimulatedBus::car(OLD);

        for node in [NodeId::FRONT_BMS, NodeId::REAR_BMS, NodeId::DISPLAY] {
            let answer = ask(&mut bus, node, Request::Read(SHAPE)).await;
            let refused = Answer::refuse(Request::Read(SHAPE), Refusal::UnknownParameter);
            assert_eq!(answer, Some(refused), "{node:?}");
        }
    }

    /// Nothing else on the bus has power, so the interface holds the frames
    /// until a node acknowledges them.
    #[tokio::test(start_paused = true)]
    async fn a_sleeping_node_wakes_at_a_version_request() {
        let mut node = Node::new(NodeId::FRONT_BMS, OLD);
        node.sleep();
        let mut bus = SimulatedBus::new([node]);

        assert_eq!(ask(&mut bus, NodeId::FRONT_BMS, Request::Info).await, None);
        let state = |bus: &SimulatedBus| bus.node(NodeId::FRONT_BMS).unwrap().state();
        assert_eq!(state(&bus), NodeState::Asleep);

        // The bootloader waits before it starts the application.
        assert_eq!(version_of(&mut bus, NodeId::FRONT_BMS).await, None);
        sleep(Duration::from_millis(10)).await;
        assert_eq!(version_of(&mut bus, NodeId::FRONT_BMS).await, Some(OLD));
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_answer_comes_at_the_next_request() {
        let mut bus = SimulatedBus::car(OLD);
        bus.node_mut(NodeId::DISPLAY).unwrap().lose_answers(1);

        assert_eq!(version_of(&mut bus, NodeId::DISPLAY).await, None);
        assert_eq!(version_of(&mut bus, NodeId::DISPLAY).await, Some(OLD));
    }

    /// Every message decodes, which checks its CRC, and its counter goes up by
    /// one. The interface reports the time at which it was sent.
    #[tokio::test(start_paused = true)]
    async fn a_session_hears_the_messages_of_the_parked_car() {
        let simulation = Simulation::new(SimulatedBus::car(OLD));
        let mut interface = simulation.interface();
        let begin = Instant::now();
        let mut last = HashMap::new();
        let mut times = Vec::new();

        let _ = timeout(Duration::from_secs(1), async {
            loop {
                let event = std::future::poll_fn(|cx| interface.poll_event(cx)).await;
                let event = event.unwrap();
                let BusEvent::Frame { frame, .. } = event.event else {
                    panic!("{event}");
                };
                let id = frame.id().as_raw() as u16;
                let (_, counter) = Message::decode(id, frame.data()).unwrap();
                if let Some((before, count)) = last.insert(id, (counter, 1)) {
                    assert_eq!(counter, aphid_can::AliveCounter::next(before));
                    last.insert(id, (counter, count + 1));
                }
                let late = begin.elapsed().as_micros() as u64 - event.time_us;
                assert!(late <= 1_000, "{late} us");
                times.push(event.time_us);
            }
        })
        .await;

        assert!(times.is_sorted());
        let count = |id| last.get(&id).map_or(0, |(_, count)| *count);
        // The contactor command and the status of each BMS, every 10 ms.
        for id in [0x100, 0x111, 0x112] {
            assert!((99..=100).contains(&count(id)), "{id:#x}: {}", count(id));
        }
        assert_eq!(last.len(), 5 + 2 * 3);
    }

    #[tokio::test]
    async fn an_interface_can_be_plugged_in_again() {
        let simulation = Simulation::new(SimulatedBus::car(OLD));
        let session = Session::simulate(&simulation).await.unwrap();
        simulation.unplug();
        session.disconnect().await;

        let session = Session::simulate(&simulation).await.unwrap();

        let mut bus = session.claim("Scanning").unwrap();
        assert_eq!(version_of(&mut bus, NodeId::VCM).await, Some(OLD));
    }
}
