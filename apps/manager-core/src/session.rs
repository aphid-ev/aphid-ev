//! A connection to the bus that several parts of a program share.
//!
//! A [`Session`] owns the CAN interface on a thread of its own. Everything it
//! hears goes to every [`Listener`]. Sending takes a [`Claim`], and there is
//! one at a time, so that two requests never mix on the bus.

use std::fmt;
use std::future::{Future, poll_fn};
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::thread;
use std::time::Duration;

use boot_protocol::NodeId;
use can_usb_host::TimedEvent;
use can_usb_protocol::{BusEvent, DeviceInfo, FrameId};
use tokio::runtime::{self, Handle};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Sleep, sleep};

use crate::bus::{Bus, BusError, Frame};

/// Events a listener can be behind before it loses the oldest ones. A full bus
/// at 500 kbit/s carries about 4000 frames of eight bytes in a second.
pub const LISTENER_EVENTS: usize = 4096;

/// How long a session that waits for its listeners sleeps before it looks at
/// them again.
const LISTENER_POLL_INTERVAL: Duration = Duration::from_millis(1);

/// What a session runs on, such as the CAN/USB interface.
///
/// Each method wakes `cx` when it may have more to say. Every error ends the
/// session.
pub trait Interface {
    /// Whether the events can wait for the listeners, as those of a recorded
    /// log can. They then start when there is a listener, and none is lost to
    /// a slow one.
    const WAITS_FOR_LISTENERS: bool = false;

    /// The next thing that happened on the bus.
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Result<TimedEvent, End>>;

    /// Takes `frame`. Pending means that it has not been taken.
    fn poll_send(
        &mut self,
        frame: &can_usb_protocol::Frame,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), End>>;

    /// Ready when every frame taken has reached the interface.
    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), End>>;
}

/// Why no session could be started.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("no CAN/USB interface is plugged in")]
    NotFound,
    #[error("another program is using the CAN/USB interface")]
    InUse,
    #[error("CAN/USB interface: {0}")]
    Interface(can_usb_host::Error),
    #[error("could not open the log {}: {error}", path.display())]
    Log { path: PathBuf, error: io::Error },
    #[error("could not start the session: {0}")]
    Thread(#[from] io::Error),
}

/// Whether a session has its interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Connected(Source),
    /// The interface is free. A session does not come back from this.
    Ended(End),
}

impl State {
    pub fn has_ended(&self) -> bool {
        matches!(self, Self::Ended(_))
    }
}

/// Where a session gets its frames from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The car, through a CAN/USB interface with this firmware version and
    /// serial number.
    Interface(DeviceInfo),
    /// A simulated car. A program has to tell its user.
    Simulated,
    /// A recorded log, which can only be listened to. A program has to tell its
    /// user.
    Log(PathBuf),
}

/// Why a session ended.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum End {
    #[error("the program disconnected")]
    Disconnected,
    #[error("the interface was unplugged or reset")]
    Unplugged,
    /// Every frame of a recorded log has been given to the listeners.
    #[error("the log has ended. Lines that could not be read: {skipped}")]
    LogEnded { skipped: u64 },
    #[error("{0}")]
    Failed(String),
}

impl End {
    /// Waits until the session with this `state` ends.
    pub async fn of(mut state: watch::Receiver<State>) -> Self {
        match state.wait_for(State::has_ended).await.as_deref() {
            Ok(State::Ended(end)) => end.clone(),
            _ => Self::Failed("the session stopped".into()),
        }
    }
}

impl From<End> for BusError {
    fn from(end: End) -> Self {
        Self(Box::new(end))
    }
}

/// What a part of the program does with its [`Claim`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// It replaces the firmware of this node, which has no valid application if
    /// the session ends before it is done. A program has to ask its user before
    /// it ends such a session.
    Update(NodeId),
    /// The same for several ECUs, one after the other.
    UpdateCar,
    /// Something that can stop at any time. Holds what the user is told.
    Other(String),
}

impl fmt::Display for Purpose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Update(node) => match node.name() {
                Some(name) => write!(f, "Updating the {name}"),
                None => write!(f, "Updating node {}", node.get()),
            },
            Self::UpdateCar => f.write_str("Updating the ECUs"),
            Self::Other(purpose) => f.write_str(purpose),
        }
    }
}

impl<T: Into<String>> From<T> for Purpose {
    fn from(purpose: T) -> Self {
        Self::Other(purpose.into())
    }
}

/// Why there is no [`Claim`] to get.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClaimError {
    /// Another part of the program has it.
    #[error("the bus is busy: {0}")]
    Busy(Purpose),
    #[error("nothing can be sent, because the session replays a recorded log")]
    Recorded,
}

/// A connection to the bus. It ends when this is dropped.
///
/// Every method works from any executor.
pub struct Session {
    /// Weak, so that the listeners end with the thread of the session.
    events: broadcast::WeakSender<TimedEvent>,
    requests: mpsc::Sender<Request>,
    state: watch::Receiver<State>,
    user: User,
    runtime: Handle,
    /// A clone in every task keeps the thread alive until the task is done.
    tasks: mpsc::Sender<()>,
    /// Ends the session when it is dropped.
    _stop: oneshot::Sender<()>,
}

impl Session {
    /// Starts a thread, opens an interface on it with `open`, and runs the
    /// session there.
    pub async fn open<I: Interface>(
        open: impl AsyncFnOnce() -> Result<(I, Source), ConnectError> + Send + 'static,
    ) -> Result<Self, ConnectError> {
        let (opened, session) = oneshot::channel();

        thread::Builder::new()
            .name("can-session".into())
            .spawn(move || {
                let runtime = match runtime::Builder::new_current_thread().enable_time().build() {
                    Ok(runtime) => runtime,
                    Err(error) => return drop(opened.send(Err(error.into()))),
                };

                runtime.block_on(async {
                    match open().await {
                        Ok((interface, source)) => {
                            let (session, run) = Self::start(interface, source);
                            // Dropped when nobody waits for it, which ends it.
                            drop(opened.send(Ok(session)));
                            run.await;
                        }
                        Err(error) => drop(opened.send(Err(error))),
                    }
                });
            })?;

        session
            .await
            .unwrap_or_else(|_| Err(io::Error::other("its thread stopped").into()))
    }

    /// A session on the current runtime. It runs while the future is polled.
    pub(crate) fn start<I: Interface>(
        interface: I,
        source: Source,
    ) -> (Self, impl Future<Output = ()> + use<I>) {
        let events = broadcast::Sender::new(LISTENER_EVENTS);
        let (requests, next_request) = mpsc::channel(1);
        let (state, watch) = watch::channel(State::Connected(source));
        let (stop, stopped) = oneshot::channel();
        let (tasks, mut running) = mpsc::channel(1);

        let session = Self {
            events: events.downgrade(),
            requests,
            state: watch,
            user: User::default(),
            runtime: Handle::current(),
            tasks,
            _stop: stop,
        };
        let driver = Driver {
            interface,
            events,
            has_been_heard: false,
            listener_poll: None,
            requests: next_request,
            sending: None,
            stopped,
        };
        let run = async move {
            // `run` drops the interface, so it is free when the state says so.
            let end = driver.run().await;
            state.send_replace(State::Ended(end));

            while running.recv().await.is_some() {}
        };

        (session, run)
    }

    /// Hears everything on the bus from now on.
    pub fn listen(&self) -> Listener {
        Listener(match self.events.upgrade() {
            Some(events) => events.subscribe(),
            // The session has ended, and this channel has no sender either.
            None => broadcast::channel(1).1,
        })
    }

    /// Takes the bus for sending, until the claim is dropped. `purpose` is what
    /// others are told in the meantime.
    pub fn claim(&self, purpose: impl Into<Purpose>) -> Result<Claim, ClaimError> {
        if matches!(*self.state.borrow(), State::Connected(Source::Log(_))) {
            return Err(ClaimError::Recorded);
        }

        Ok(Claim {
            _turn: self.user.take_turn(purpose.into())?,
            listener: self.listen(),
            requests: self.requests.clone(),
            state: self.state.clone(),
        })
    }

    /// What the bus is used for now, `None` when nobody has a claim.
    pub fn purpose(&self) -> Option<Purpose> {
        self.user.purpose().clone()
    }

    /// The state now and its changes.
    pub fn state(&self) -> watch::Receiver<State> {
        self.state.clone()
    }

    /// Runs `task` on the thread of the session, for a program without a tokio
    /// runtime of its own. [`update`](crate::update::update) needs one for its
    /// timeouts. The task shares the thread with the bus, so it must not block.
    ///
    /// The task is not stopped when the session ends. Its claim and its
    /// listeners then tell it.
    pub fn spawn<F>(&self, task: F) -> JoinHandle<F::Output>
    where
        F: Future<Output: Send> + Send + 'static,
    {
        let running = self.tasks.clone();

        self.runtime.spawn(async move {
            let _running = running;
            task.await
        })
    }

    /// Ends the session and waits until it has let go of the interface.
    pub async fn disconnect(self) {
        let mut state = self.state();
        drop(self);
        // An error means that the thread is gone, and the interface with it.
        let _ = state.wait_for(State::has_ended).await;
    }
}

/// Something that reached a [`Listener`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Event(TimedEvent),
    /// The listener was too slow and lost this many events. The ones after
    /// them follow.
    Missed(u64),
}

/// Hears everything on the bus: frames, bus errors, changes of the bus state,
/// and frames that the interface lost. It does not hold up the session or the
/// other listeners.
///
/// A clone hears what comes after it was made.
pub struct Listener(broadcast::Receiver<TimedEvent>);

impl Listener {
    /// Waits for the next event. `None` means that the session has ended. A
    /// dropped call has not lost an event.
    pub async fn next(&mut self) -> Option<Heard> {
        match self.0.recv().await {
            Ok(event) => Some(Heard::Event(event)),
            Err(RecvError::Lagged(missed)) => Some(Heard::Missed(missed)),
            Err(RecvError::Closed) => None,
        }
    }
}

impl Clone for Listener {
    fn clone(&self) -> Self {
        Self(self.0.resubscribe())
    }
}

/// The right to send on the bus of a [`Session`]. It receives what comes after
/// it was made.
pub struct Claim {
    _turn: Turn,
    listener: Listener,
    requests: mpsc::Sender<Request>,
    state: watch::Receiver<State>,
}

impl Claim {
    /// Why the session ended.
    async fn end(&self) -> BusError {
        End::of(self.state.clone()).await.into()
    }
}

impl Bus for Claim {
    /// The frames go to the session together, so a block of an update does not
    /// wait for its thread once per frame.
    async fn send(&mut self, frames: &[Frame]) -> Result<(), BusError> {
        let frames = frames
            .iter()
            .map(|frame| can_usb_protocol::Frame::new(frame.id(), frame.data()))
            .collect::<Result<_, _>>()
            .map_err(|error| BusError(Box::new(error)))?;
        let (taken, all_taken) = oneshot::channel();
        let request = Request {
            frames,
            sent: 0,
            taken,
        };

        if self.requests.send(request).await.is_ok() && all_taken.await.is_ok() {
            Ok(())
        } else {
            Err(self.end().await)
        }
    }

    /// Everything but standard frames is skipped, also what this lost by being
    /// too slow. A missing answer shows up as a timeout in the caller.
    async fn receive(&mut self) -> Result<Frame, BusError> {
        while let Some(heard) = self.listener.next().await {
            if let Heard::Event(event) = heard
                && let BusEvent::Frame { frame, .. } = event.event
                && let FrameId::Standard(id) = frame.id()
                && let Some(frame) = Frame::new(id, frame.data())
            {
                return Ok(frame);
            }
        }

        Err(self.end().await)
    }
}

/// What the holder of the [`Claim`] is doing, if there is one.
#[derive(Clone, Default)]
struct User(Arc<Mutex<Option<Purpose>>>);

impl User {
    fn purpose(&self) -> MutexGuard<'_, Option<Purpose>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take_turn(&self, purpose: Purpose) -> Result<Turn, ClaimError> {
        let mut user = self.purpose();
        match &*user {
            Some(purpose) => Err(ClaimError::Busy(purpose.clone())),
            None => {
                *user = Some(purpose);
                Ok(Turn(self.clone()))
            }
        }
    }
}

/// Lets the next one claim the bus when it is dropped.
struct Turn(User);

impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.purpose() = None;
    }
}

/// Frames to send, from a [`Claim`].
struct Request {
    frames: Vec<can_usb_protocol::Frame>,
    /// How many of them the interface has taken.
    sent: usize,
    /// Told when it has all of them. Closed when the caller gives up.
    taken: oneshot::Sender<()>,
}

/// The side of the session that has the interface.
struct Driver<I> {
    interface: I,
    events: broadcast::Sender<TimedEvent>,
    /// Whether there has been a listener.
    has_been_heard: bool,
    listener_poll: Option<Pin<Box<Sleep>>>,
    requests: mpsc::Receiver<Request>,
    sending: Option<Request>,
    stopped: oneshot::Receiver<()>,
}

impl<I: Interface> Driver<I> {
    async fn run(mut self) -> End {
        poll_fn(|cx| self.poll(cx)).await
    }

    /// Receives and sends by turns. Waiting for one must not stop the other: on
    /// a bus where no node acknowledges, sending waits forever while the bus
    /// errors keep coming.
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<End> {
        loop {
            if Pin::new(&mut self.stopped).poll(cx).is_ready() {
                return Poll::Ready(End::Disconnected);
            }

            let event = match self.poll_listeners(cx) {
                Poll::Ready(()) => self.interface.poll_event(cx),
                Poll::Pending => Poll::Pending,
            };
            let sent = self.poll_requests(cx);
            if event.is_pending() && sent.is_pending() {
                return Poll::Pending;
            }

            if let Poll::Ready(event) = event {
                match event {
                    // An error means that nobody listens.
                    Ok(event) => drop(self.events.send(event)),
                    Err(end) => return Poll::Ready(end),
                }
            }
            if let Poll::Ready(Err(end)) = sent {
                return Poll::Ready(end);
            }
        }
    }

    /// Ready when the listeners can take an event. A channel cannot tell when
    /// that happens, so this looks again after a while.
    fn poll_listeners(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if !I::WAITS_FOR_LISTENERS {
            return Poll::Ready(());
        }

        loop {
            self.has_been_heard |= self.events.receiver_count() > 0;
            if self.has_been_heard && self.events.len() < LISTENER_EVENTS {
                return Poll::Ready(());
            }

            let again = self
                .listener_poll
                .get_or_insert_with(|| Box::pin(sleep(LISTENER_POLL_INTERVAL)));
            ready!(again.as_mut().poll(cx));
            self.listener_poll = None;
        }
    }

    /// Ready when a request is done with, whether it was sent or given up.
    fn poll_requests(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), End>> {
        let mut request = match self.sending.take() {
            Some(request) => request,
            None => match ready!(self.requests.poll_recv(cx)) {
                Some(request) => request,
                // The session is gone too, so `stopped` ends this.
                None => return Poll::Pending,
            },
        };

        if request.taken.poll_closed(cx).is_ready() {
            return Poll::Ready(Ok(()));
        }

        match self.poll_request(&mut request, cx) {
            Poll::Ready(Ok(())) => {
                // An error means that the caller gave up at the last moment.
                let _ = request.taken.send(());
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Err(end)) => Poll::Ready(Err(end)),
            Poll::Pending => {
                self.sending = Some(request);
                Poll::Pending
            }
        }
    }

    fn poll_request(
        &mut self,
        request: &mut Request,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), End>> {
        while let Some(frame) = request.frames.get(request.sent) {
            ready!(self.interface.poll_send(frame, cx))?;
            request.sent += 1;
        }

        self.interface.poll_flush(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, NodeState, SimulatedBus, SimulatedInterface, Simulation};
    use crate::update::tests::image;
    use crate::update::{Step, Timeouts, UpdateError, update};
    use boot_protocol::{Command, RESPONSE_ID};
    use can_usb_protocol::BusState;
    use std::time::Duration;
    use tokio::time::{Instant, timeout};

    const NODE: NodeId = NodeId::MASTER;

    /// A bus with something that acknowledges, and no node.
    fn quiet() -> Simulation {
        let mut bus = SimulatedBus::new([]);
        bus.acknowledge_always();
        Simulation::new(bus)
    }

    /// A node without an application, which has just been switched on.
    fn blank() -> Simulation {
        let mut node = Node::blank(NODE);
        node.power_on();
        Simulation::new(SimulatedBus::new([node]))
    }

    /// A session on the runtime of the test, so that it shares its clock.
    fn session(simulation: &Simulation) -> Session {
        let (session, run) = Session::start(simulation.interface(), Source::Simulated);
        tokio::spawn(run);
        session
    }

    fn lost(lost: u16) -> BusEvent {
        BusEvent::Overrun {
            timestamp_us: 0,
            lost,
        }
    }

    async fn ended(session: &Session) -> End {
        End::of(session.state()).await
    }

    /// Everything `listener` hears until the session ends.
    async fn rest(mut listener: Listener) -> Vec<Heard> {
        let mut heard = Vec::new();
        while let Some(next) = listener.next().await {
            heard.push(next);
        }
        heard
    }

    /// A program without tokio, like the window, updates a node on the thread
    /// of the session. This one runs on the real clock.
    #[test]
    fn runs_an_update_on_its_own_thread_for_another_executor() {
        let without_timers = runtime::Builder::new_current_thread().build().unwrap();
        let simulation = blank();

        without_timers.block_on(async {
            let session = Session::simulate(&simulation).await.unwrap();
            let mut bus = session.claim("Updating").unwrap();

            session
                .spawn(async move {
                    let timeouts = Timeouts {
                        probe_interval: Duration::from_millis(10),
                        start: Duration::from_millis(10),
                        ..Timeouts::default()
                    };
                    update(&mut bus, NODE, &image(4000), &timeouts, |_| {}).await
                })
                .await
                .unwrap()
                .unwrap();
            session.disconnect().await;
        });

        assert!(
            simulation
                .with_bus(|bus| bus.node(NODE).unwrap().running())
                .is_some()
        );
        assert!(!simulation.is_shared());
    }

    #[tokio::test]
    async fn a_task_can_tell_why_the_session_ended() {
        let simulation = quiet();
        let session = Session::simulate(&simulation).await.unwrap();
        let mut bus = session.claim("Waiting").unwrap();
        let task = session.spawn(async move { bus.receive().await });

        simulation.unplug();

        assert_eq!(
            task.await.unwrap().unwrap_err().to_string(),
            "CAN interface: the interface was unplugged or reset"
        );
    }

    #[tokio::test]
    async fn tells_why_it_could_not_open() {
        for error in [ConnectError::NotFound, ConnectError::InUse] {
            let expected = error.to_string();
            let result =
                Session::open(async move || Err::<(SimulatedInterface, _), _>(error)).await;

            assert_eq!(result.err().unwrap().to_string(), expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn every_listener_hears_everything_with_its_time() {
        let simulation = quiet();
        let session = session(&simulation);
        let listeners = [session.listen(), session.listen()];
        let events = [
            BusEvent::Frame {
                timestamp_us: 1,
                frame: can_usb_protocol::Frame::new(0x123u16, &[1, 2]).unwrap(),
            },
            BusEvent::BusError {
                timestamp_us: 2,
                error: can_usb_protocol::BusError::Acknowledge,
            },
            BusEvent::BusState {
                timestamp_us: 3,
                state: BusState::ErrorPassive,
                tec: 128,
                rec: 0,
            },
            lost(7),
        ];

        tokio::time::sleep(Duration::from_millis(5)).await;
        simulation.report(events);
        tokio::time::sleep(Duration::from_millis(5)).await;
        session.disconnect().await;

        let expected = events.map(|event| {
            Heard::Event(TimedEvent {
                time_us: 5000,
                event,
            })
        });
        for listener in listeners {
            assert_eq!(rest(listener).await, expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_listener_loses_events_without_holding_up_another() {
        let simulation = quiet();
        let session = session(&simulation);
        let slow = session.listen();
        let mut quick = session.listen();

        for _ in 0..3 {
            simulation.report((0..LISTENER_EVENTS).map(|_| lost(1)));
            for _ in 0..LISTENER_EVENTS {
                assert!(matches!(quick.next().await, Some(Heard::Event(_))));
            }
        }
        session.disconnect().await;

        let heard = rest(slow).await;
        assert_eq!(heard[0], Heard::Missed(2 * LISTENER_EVENTS as u64));
        assert_eq!(heard.len(), 1 + LISTENER_EVENTS);
    }

    #[tokio::test(start_paused = true)]
    async fn one_at_a_time_may_send() {
        let session = session(&quiet());

        let claim = session.claim(Purpose::Update(NodeId::REAR_BMS)).unwrap();
        let busy = session.claim("Reading parameters").err().unwrap();
        assert_eq!(busy.to_string(), "the bus is busy: Updating the rear BMS");
        assert_eq!(session.purpose(), Some(Purpose::Update(NodeId::REAR_BMS)));

        drop(claim);
        assert_eq!(session.purpose(), None);
        assert!(session.claim("Reading parameters").is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_listener_hears_the_answers_during_an_update() {
        let simulation = blank();
        let session = session(&simulation);
        let listener = session.listen();
        let mut bus = session.claim("Updating").unwrap();
        let image = image(8000);

        update(&mut bus, NODE, &image, &Timeouts::default(), |_| {})
            .await
            .unwrap();
        session.disconnect().await;

        let (running, blocks) = simulation.with_bus(|bus| {
            (
                bus.node(NODE).unwrap().running(),
                bus.node(NODE).unwrap().blocks_written(),
            )
        });
        assert_eq!(running, Some(image.version()));
        let answers = rest(listener)
            .await
            .into_iter()
            .filter(|heard| {
                matches!(heard, Heard::Event(TimedEvent { event: BusEvent::Frame { frame, .. }, .. })
                    if frame.id() == FrameId::Standard(RESPONSE_ID))
            })
            .count();
        // To the probe, the erase and each block.
        assert_eq!(answers, 2 + blocks);
    }

    #[tokio::test(start_paused = true)]
    async fn says_which_interface_it_has_until_it_is_unplugged() {
        let simulation = quiet();
        let session = session(&simulation);
        let mut listener = session.listen();
        assert_eq!(
            *session.state().borrow(),
            State::Connected(Source::Simulated)
        );

        simulation.unplug();

        assert_eq!(ended(&session).await, End::Unplugged);
        assert_eq!(listener.next().await, None);
        assert!(!simulation.is_shared());
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_fails_when_the_interface_is_unplugged() {
        let simulation = blank();
        let session = session(&simulation);
        let mut bus = session.claim("Updating").unwrap();

        let result = update(&mut bus, NODE, &image(8000), &Timeouts::default(), |step| {
            if matches!(step, Step::Programming { done, .. } if done > 0) {
                simulation.unplug();
            }
        })
        .await;

        let Err(UpdateError::Bus(error)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(
            error.to_string(),
            "CAN interface: the interface was unplugged or reset"
        );
        assert_eq!(
            simulation.with_bus(|bus| bus.node(NODE).unwrap().state()),
            NodeState::Bootloader
        );
    }

    #[tokio::test(start_paused = true)]
    async fn disconnecting_ends_a_wait_for_an_answer_and_frees_the_interface() {
        let simulation = quiet();
        let session = session(&simulation);
        let mut bus = session.claim("Waiting").unwrap();
        let answer = tokio::spawn(async move { bus.receive().await });
        tokio::task::yield_now().await;
        assert!(simulation.is_shared());

        session.disconnect().await;

        assert!(!simulation.is_shared());
        assert_eq!(
            answer.await.unwrap().unwrap_err().to_string(),
            "CAN interface: the program disconnected"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_the_session_frees_the_interface() {
        let simulation = quiet();
        let session = session(&simulation);
        let mut state = session.state();

        drop(session);

        let state = state.wait_for(State::has_ended).await.unwrap();
        assert_eq!(*state, State::Ended(End::Disconnected));
        assert!(!simulation.is_shared());
    }

    /// Nobody acknowledges, so the interface fills up and the send waits. The
    /// bus errors still reach the listeners, and what the caller gave up on is
    /// not sent when a node turns up later.
    #[tokio::test(start_paused = true)]
    async fn a_send_that_waits_forever_does_not_stop_the_listeners() {
        let mut node = Node::blank(NODE);
        node.switch_off();
        let simulation = Simulation::new(SimulatedBus::new([node]));
        let session = session(&simulation);
        let mut listener = session.listen();
        let mut bus = session.claim("Asking").unwrap();
        let frames = [Frame::command(NODE, &Command::Start); 100];
        let begin = Instant::now();

        let (sent, heard) =
            tokio::join!(timeout(Duration::from_secs(1), bus.send(&frames)), async {
                tokio::time::sleep(Duration::from_millis(500)).await;
                simulation.report([lost(1)]);
                listener.next().await.unwrap();
                begin.elapsed()
            });

        assert!(sent.is_err());
        assert_eq!(heard, Duration::from_millis(500));

        let held = simulation.with_bus(|bus| {
            bus.node_mut(NODE).unwrap().power_on();
            bus.sent()
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(held < frames.len());
        assert_eq!(simulation.with_bus(|bus| bus.sent()), held);

        bus.send(&frames[..1]).await.unwrap();
        assert_eq!(simulation.with_bus(|bus| bus.sent()), held + 1);
    }
}
