//! What the window is connected to. Every page shares one [`Connection`].

mod recording;
mod updating;

use std::future::Future;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use boot_protocol::NodeId;
use gpui::{AppContext as _, Context, SharedString, Task};
use manager_core::monitor::{BusMonitor, BusStatus};
use manager_core::replay::Pace;
use manager_core::scan::EcuStatus;
use manager_core::session::{ConnectError, End, Heard, Purpose, Session, Source, State};
use manager_core::simulation::Simulation;
use parameters::Info;

pub use self::recording::BusRecording;
pub use self::updating::{EcuState, EcuUpdate, UpdateSettings, Updating};
use crate::capitalized;
use crate::notice::Notice;

/// Something the user can connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Interface,
    Simulation,
    Log,
}

/// Why there is no connection, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub title: SharedString,
    /// What it means or what to do.
    pub advice: SharedString,
}

impl Problem {
    pub(crate) fn new(title: impl Into<SharedString>, advice: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            advice: advice.into(),
        }
    }

    pub(crate) fn notice(&self) -> Notice {
        Notice::failure(self.title.clone(), self.advice.clone())
    }
}

impl From<ConnectError> for Problem {
    fn from(error: ConnectError) -> Self {
        let advice = match &error {
            ConnectError::NotFound => "Plug it in and connect again.",
            ConnectError::InUse => {
                "It may be the command line of the manager, or can-usb. Stop that program and \
                 connect again."
            }
            ConnectError::Interface(_) => "Unplug it, plug it in again and connect.",
            ConnectError::Log { .. } => "Choose another file.",
            ConnectError::Thread(_) => "Restart the manager.",
        };
        let title = match error {
            ConnectError::NotFound => "No CAN/USB interface is plugged in".into(),
            ConnectError::InUse => "Another program is using the CAN/USB interface".into(),
            error => capitalized(error.to_string()),
        };
        Self::new(title, advice)
    }
}

impl From<End> for Problem {
    fn from(end: End) -> Self {
        match end {
            End::Unplugged => Self::new(
                "The interface was unplugged",
                "It may also have been reset. Check the USB cable and connect again.",
            ),
            end => Self::new("The connection ended", capitalized(format!("{end}."))),
        }
    }
}

enum Phase {
    /// Has the reason when the user did not choose to disconnect.
    Disconnected(Option<Problem>),
    Connecting {
        target: Target,
        _connecting: Task<()>,
    },
    Connected(Box<Live>),
    /// The session has not let go of its interface yet.
    Disconnecting {
        _disconnecting: Task<()>,
    },
}

/// What the scans of the car have found.
#[derive(Default)]
pub struct Scan {
    found: Vec<(NodeId, EcuStatus)>,
    problem: Option<Problem>,
    running: Option<Task<()>>,
}

impl Scan {
    /// Every ECU as the last complete scan found it. Empty before the first one.
    pub fn found(&self) -> &[(NodeId, EcuStatus)] {
        &self.found
    }

    /// Why the last scan is not complete.
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

/// The end of a recorded log.
struct LogEnd {
    at: Instant,
    /// The lines that could not be read.
    skipped: u64,
}

/// A session and what it has heard.
pub struct Live {
    session: Session,
    source: Source,
    monitor: BusMonitor,
    status: BusStatus,
    load_percent: f32,
    /// When a log has been replayed to its end. What it showed stays until the
    /// user closes it.
    log_ended: Option<LogEnd>,
    recording: Option<BusRecording>,
    scan: Scan,
    update: Option<Updating>,
    update_problem: Option<Problem>,
    updates_ended: usize,
    _listening: Task<()>,
    _refreshing: Task<()>,
}

impl Live {
    /// To listen to, and to send on with a claim.
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Everything heard so far.
    pub fn monitor(&self) -> &BusMonitor {
        &self.monitor
    }

    pub fn status(&self) -> BusStatus {
        self.status
    }

    /// The load of the bus, from the last [`Connection::REFRESH`].
    pub fn load_percent(&self) -> f32 {
        self.load_percent
    }

    /// The lines that could not be read, when a log has ended.
    pub fn log_ended(&self) -> Option<u64> {
        self.log_ended.as_ref().map(|end| end.skipped)
    }

    /// The time to compare with what the monitor has heard. It stands still when
    /// a log has ended, so that its last messages do not seem to stop.
    pub fn now(&self) -> Instant {
        self.log_ended
            .as_ref()
            .map_or_else(Instant::now, |end| end.at)
    }

    pub fn scan(&self) -> &Scan {
        &self.scan
    }

    /// Nothing can be sent to the ECUs in a log.
    pub fn can_send(&self) -> bool {
        !matches!(self.source, Source::Log(_))
    }
}

/// The connection of the window. It tells its observers when something that
/// they show has changed, which is less often than a frame is received.
pub struct Connection {
    phase: Phase,
    simulation: Simulation,
    settings: UpdateSettings,
    interface_is_plugged_in: Option<bool>,
    _watching: Option<Task<()>>,
}

impl Connection {
    /// How often the numbers on the window change. The status of the bus
    /// changes at once.
    pub const REFRESH: Duration = Duration::from_millis(500);

    /// Starts without a connection. `simulation` is the car behind
    /// [`Target::Simulation`].
    pub fn new(simulation: Simulation, cx: &mut Context<Self>) -> Self {
        // The program waits for this, so that the interface is left in order.
        cx.on_app_quit(|this, _| {
            let phase = std::mem::replace(&mut this.phase, Phase::Disconnected(None));
            async move {
                if let Phase::Connected(live) = phase {
                    live.session.disconnect().await;
                }
            }
        })
        .detach();

        Self {
            phase: Phase::Disconnected(None),
            simulation,
            settings: UpdateSettings::default(),
            interface_is_plugged_in: None,
            _watching: None,
        }
    }

    /// Updates with `settings` in place of the firmware inside this program.
    pub fn with_settings(self, settings: UpdateSettings) -> Self {
        Self { settings, ..self }
    }

    pub fn settings(&self) -> &UpdateSettings {
        &self.settings
    }

    /// Looks from now on whether an interface is plugged in. It never opens it.
    pub fn watch_interface(&mut self, cx: &mut Context<Self>) {
        self._watching = Some(cx.spawn(async move |this, cx| {
            loop {
                let is_plugged_in = cx
                    .background_spawn(async { Session::is_interface_plugged_in() })
                    .await;
                let updated = this.update(cx, |this, cx| {
                    if this.interface_is_plugged_in != Some(is_plugged_in) {
                        this.interface_is_plugged_in = Some(is_plugged_in);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
                cx.background_executor().timer(Self::REFRESH).await;
            }
        }));
    }

    /// `None` when this does not [watch](Self::watch_interface) it.
    pub fn interface_is_plugged_in(&self) -> Option<bool> {
        self.interface_is_plugged_in
    }

    pub fn live(&self) -> Option<&Live> {
        match &self.phase {
            Phase::Connected(live) => Some(live),
            _ => None,
        }
    }

    pub fn problem(&self) -> Option<&Problem> {
        match &self.phase {
            Phase::Disconnected(problem) => problem.as_ref(),
            _ => None,
        }
    }

    /// What it is connecting to now.
    pub fn connecting(&self) -> Option<Target> {
        match &self.phase {
            Phase::Connecting { target, .. } => Some(*target),
            _ => None,
        }
    }

    /// Whether the user can choose something to connect to.
    pub fn can_connect(&self) -> bool {
        matches!(self.phase, Phase::Disconnected(_))
    }

    /// The ECU whose firmware is being replaced. Ask the user before the
    /// connection ends.
    pub fn updating(&self) -> Option<NodeId> {
        let live = self.live()?;
        match live.session.purpose()? {
            Purpose::Update(node) => Some(node),
            Purpose::UpdateCar => live.update()?.current().map(|(_, ecu)| ecu.node),
            Purpose::Other(_) => None,
        }
    }

    pub fn connect_interface(&mut self, cx: &mut Context<Self>) {
        self.connect(Target::Interface, Session::connect(), cx);
    }

    pub fn connect_simulation(&mut self, cx: &mut Context<Self>) {
        let simulation = self.simulation.clone();
        let session = async move { Session::simulate(&simulation).await };
        self.connect(Target::Simulation, session, cx);
    }

    pub fn open_log(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.connect(Target::Log, Session::replay(path, Pace::Recorded), cx);
    }

    /// Connects through `session`, unless there is a connection already.
    pub(crate) fn connect(
        &mut self,
        target: Target,
        session: impl Future<Output = Result<Session, ConnectError>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if !self.can_connect() {
            return;
        }

        self.phase = Phase::Connecting {
            target,
            _connecting: cx.spawn(async move |this, cx| {
                let session = session.await;
                // An error means that the window is gone.
                let _ = this.update(cx, |this, cx| {
                    this.phase = match session {
                        Ok(session) => Self::connected(session, cx),
                        Err(error) => Phase::Disconnected(Some(error.into())),
                    };
                    this.scan(cx);
                    cx.notify();
                });
            }),
        };
        cx.notify();
    }

    /// Shows `problem`, unless there is a connection.
    pub(crate) fn fail(&mut self, problem: Problem, cx: &mut Context<Self>) {
        if let Phase::Disconnected(last) = &mut self.phase {
            *last = Some(problem);
            cx.notify();
        }
    }

    fn connected(session: Session, cx: &mut Context<Self>) -> Phase {
        let state = session.state();
        let source = match &*state.borrow() {
            State::Connected(source) => source.clone(),
            State::Ended(end) => return Phase::Disconnected(Some(end.clone().into())),
        };

        let mut listener = session.listen();
        let listening = cx.spawn(async move |this, cx| {
            while let Some(heard) = listener.next().await {
                if this.update(cx, |this, cx| this.hear(heard, cx)).is_err() {
                    return;
                }
            }
            let end = End::of(state).await;
            let _ = this.update(cx, |this, cx| this.end(end, cx));
        });
        let refreshing = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Self::REFRESH).await;
                if this.update(cx, Self::refresh).is_err() {
                    return;
                }
            }
        });

        Phase::Connected(Box::new(Live {
            session,
            source,
            monitor: BusMonitor::default(),
            status: BusStatus::Silent,
            load_percent: 0.0,
            log_ended: None,
            recording: None,
            scan: Scan::default(),
            update: None,
            update_problem: None,
            updates_ended: 0,
            _listening: listening,
            _refreshing: refreshing,
        }))
    }

    /// Looks for the ECUs of the car, unless it already does. Does nothing
    /// without a car to send to.
    pub fn scan(&mut self, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        if live.scan.is_running() || !live.can_send() {
            return;
        }

        match live.session.claim("Looking for the ECUs") {
            Ok(mut bus) => {
                let scan = live
                    .session
                    .spawn(async move { EcuStatus::scan(&mut bus).await });
                live.scan.running = Some(cx.spawn(async move |this, cx| {
                    let result = match scan.await {
                        Ok(result) => result.map_err(|error| error.to_string()),
                        Err(error) => Err(error.to_string()),
                    };
                    let _ = this.update(cx, |this, cx| this.scanned(result, cx));
                }));
            }
            Err(error) => live.scan.problem = Some(Self::scan_problem(error.to_string())),
        }
        cx.notify();
    }

    fn scanned(
        &mut self,
        result: Result<Vec<(NodeId, EcuStatus)>, String>,
        cx: &mut Context<Self>,
    ) {
        if let Phase::Connected(live) = &mut self.phase {
            live.scan.running = None;
            live.scan.problem = match result {
                Ok(found) => {
                    live.scan.found = found;
                    None
                }
                Err(error) => Some(Self::scan_problem(error)),
            };
            cx.notify();
        }
    }

    /// Updates what the last scan found, after an ECU has told about its
    /// parameters again.
    pub(crate) fn heard_info(&mut self, node: NodeId, info: Info, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        for (found, status) in &mut live.scan.found {
            if *found == node
                && let EcuStatus::Running { info: last, .. } = status
            {
                *last = Some(info);
                cx.notify();
            }
        }
    }

    fn scan_problem(error: String) -> Problem {
        Problem::new(
            "The ECUs could not be looked for",
            capitalized(format!("{error}.")),
        )
    }

    fn hear(&mut self, heard: Heard, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase {
            let now = Instant::now();
            live.monitor.hear(now, heard);
            live.record(heard);
            let status = live.monitor.status(now);
            if status != live.status {
                live.status = status;
                cx.notify();
            }
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase
            && live.log_ended.is_none()
        {
            let now = Instant::now();
            live.status = live.monitor.status(now);
            live.load_percent = live.monitor.load_percent(now);
            cx.notify();
        }
    }

    fn end(&mut self, end: End, cx: &mut Context<Self>) {
        match (&mut self.phase, end) {
            (Phase::Connected(live), End::LogEnded { skipped }) => {
                live.log_ended = Some(LogEnd {
                    at: Instant::now(),
                    skipped,
                });
                live.load_percent = 0.0;
            }
            (phase, end) => {
                let mut problem = Problem::from(end);
                if let Phase::Connected(live) = phase
                    && let Some(recording) = live.end_recording()
                {
                    problem = problem.with_recording(recording);
                }
                *phase = Phase::Disconnected(Some(problem));
            }
        }
        cx.notify();
    }

    /// Ends the session at once, also in the middle of an update.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        let phase = std::mem::replace(&mut self.phase, Phase::Disconnected(None));
        self.phase = match phase {
            Phase::Connected(mut live) => {
                let problem = live
                    .end_recording()
                    .and_then(BusRecording::problem)
                    .cloned();
                // The rest of it is dropped here, so that nothing reports this
                // as the loss of a connection.
                let Live { session, .. } = *live;
                Phase::Disconnecting {
                    _disconnecting: cx.spawn(async move |this, cx| {
                        session.disconnect().await;
                        let _ = this.update(cx, |this, cx| {
                            this.phase = Phase::Disconnected(problem);
                            cx.notify();
                        });
                    }),
                }
            }
            phase => phase,
        };
        cx.notify();
    }
}
