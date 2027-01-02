//! The update of one ECU or several. It belongs to the connection, so it goes on
//! whatever page is shown.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use boot_protocol::{NodeId, SemVer};
use gpui::{AppContext as _, Context, Task};
use jiff::Timestamp;
use manager_core::car_update::{CarUpdate, Outcome, Planned, Progress, Saved};
use manager_core::firmware::Firmware;
use manager_core::scan::EcuStatus;
use manager_core::session::{Claim, Purpose, Source};
use manager_core::update::{Step, Timeouts};
use parameters::{Parameter, Value};
use tokio::sync::mpsc;

use super::{Connection, Live, Phase, Problem};
use crate::capitalized;

/// What an update uses.
#[derive(Clone)]
pub struct UpdateSettings {
    /// What to install when the user does not choose a file.
    pub firmware: Firmware,
    /// Where the parameters are saved before an update. It is made when it is
    /// needed.
    pub directory: PathBuf,
    pub timeouts: Timeouts,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            firmware: Firmware::embedded().clone(),
            directory: std::env::home_dir()
                .unwrap_or_default()
                .join("aphid-parameters"),
            timeouts: Timeouts::default(),
        }
    }
}

/// An update that runs or has ended. It is there until the user closes it.
pub struct Updating {
    ecus: Vec<EcuUpdate>,
    /// What is left to do.
    plan: CarUpdate,
    saved: Arc<Vec<Saved>>,
    files: Vec<PathBuf>,
    running: Option<Task<()>>,
}

/// The update of one ECU.
pub struct EcuUpdate {
    pub node: NodeId,
    /// Before the update.
    pub status: EcuStatus,
    /// The version of the image.
    pub new: SemVer,
    pub state: EcuState,
    /// How much of the image has been written.
    pub percent: usize,
}

pub enum EcuState {
    Waiting,
    Running(Step),
    Updated {
        new_parameters: Vec<(&'static Parameter, Value)>,
    },
    /// It had this version already, which was not known before.
    Left(SemVer),
    /// Says why.
    Failed(String),
}

impl EcuUpdate {
    fn new(planned: &Planned, new: SemVer) -> Self {
        Self {
            node: planned.node,
            status: planned.status,
            new,
            state: EcuState::Waiting,
            percent: 0,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.state, EcuState::Updated { .. } | EcuState::Left(_))
    }

    fn take_step(&mut self, step: Step) {
        self.percent = match step {
            Step::Catching | Step::NoAnswer | Step::Caught { .. } | Step::Erasing => 0,
            Step::Programming { done, total } => done * 100 / total.max(1),
            Step::Starting | Step::Done => 100,
        };
        self.state = EcuState::Running(step);
    }

    fn end(&mut self, outcome: Outcome) {
        self.state = match outcome {
            Outcome::Updated { new_parameters, .. } => EcuState::Updated { new_parameters },
            Outcome::Left(version) => EcuState::Left(version),
            Outcome::Failed(error) => EcuState::Failed(capitalized(format!("{error}."))),
            Outcome::NotStarted => EcuState::Waiting,
        };
    }
}

impl Updating {
    fn new(plan: CarUpdate) -> Self {
        Self {
            ecus: plan
                .installs()
                .map(|(planned, image)| EcuUpdate::new(planned, image.version()))
                .collect(),
            plan,
            saved: Arc::default(),
            files: Vec::new(),
            running: None,
        }
    }

    /// Every ECU that the user has chosen, in the order of the update.
    pub fn ecus(&self) -> &[EcuUpdate] {
        &self.ecus
    }

    /// The files with the parameters from before the update.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The ECU that it works with or has stopped at, and its number from 1.
    /// `None` when every one is done.
    pub fn current(&self) -> Option<(usize, &EcuUpdate)> {
        let mut numbered = (1..).zip(&self.ecus);
        numbered.find(|(_, ecu)| !ecu.is_done())
    }

    fn hear(&mut self, node: NodeId, progress: Progress) {
        let Some(ecu) = self.ecus.iter_mut().find(|ecu| ecu.node == node) else {
            return;
        };
        match progress {
            Progress::Step(step) => ecu.take_step(step),
            Progress::Ended(outcome) => {
                self.plan.ended(node, &outcome);
                ecu.end(outcome);
            }
        }
    }
}

impl Live {
    pub fn update(&self) -> Option<&Updating> {
        self.update.as_ref()
    }

    pub fn is_updating(&self) -> bool {
        self.update.as_ref().is_some_and(Updating::is_running)
    }

    /// Why an update could not begin.
    pub fn update_problem(&self) -> Option<&Problem> {
        self.update_problem.as_ref()
    }

    /// How many times an update has ended. What a page knows about an ECU can be
    /// out of date after each one.
    pub fn updates_ended(&self) -> usize {
        self.updates_ended
    }
}

impl Connection {
    /// Saves the parameters to files and then does what `plan` says, unless an
    /// update runs already. Ask the user first.
    pub fn start_update(&mut self, plan: CarUpdate, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        if live.is_updating() || plan.installs().next().is_none() {
            return;
        }
        live.update_problem = None;
        let mut bus = match live.session.claim(Purpose::UpdateCar) {
            Ok(bus) => bus,
            Err(error) => return self.did_not_start(error.to_string(), cx),
        };

        let directory = self.settings.directory.clone();
        let is_simulated = live.source == Source::Simulated;
        let mut update = Updating::new(plan.clone());
        let reading = live.session.spawn(async move {
            let saved = plan.back_up(&mut bus, Timestamp::now(), is_simulated).await;
            (bus, saved)
        });
        update.running = Some(cx.spawn(async move |this, cx| {
            let (bus, saved) = match reading.await {
                Ok((bus, Ok(saved))) => (bus, saved),
                Ok((_, Err(error))) => {
                    let _ = this.update(cx, |this, cx| this.did_not_start(error.to_string(), cx));
                    return;
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| this.did_not_start(error.to_string(), cx));
                    return;
                }
            };
            let written = cx
                .background_spawn(async move {
                    if !saved.is_empty() {
                        fs::create_dir_all(&directory)?;
                    }
                    let files = saved.iter().map(|saved| saved.write_to(&directory));
                    let files = files.collect::<std::io::Result<Vec<_>>>()?;
                    Ok::<_, std::io::Error>((saved, files))
                })
                .await;
            let _ = this.update(cx, |this, cx| match written {
                Ok((saved, files)) => {
                    if let Phase::Connected(live) = &mut this.phase
                        && let Some(update) = &mut live.update
                    {
                        update.saved = Arc::new(saved);
                        update.files = files;
                    }
                    this.run_update(bus, cx);
                }
                Err(error) => this.did_not_start(
                    format!("the parameters could not be written to a file, {error}"),
                    cx,
                ),
            });
        }));
        live.update = Some(update);
        cx.notify();
    }

    fn did_not_start(&mut self, error: String, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase {
            live.update = None;
            live.update_problem = Some(Problem::new(
                "Nothing was updated",
                capitalized(format!("{error}.")),
            ));
            cx.notify();
        }
    }

    /// Goes on with the ECU that the update has stopped at. It does not look for
    /// the ECUs first, because that would wake one that has to be rescued.
    pub fn continue_update(&mut self, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        if live.is_updating() || live.update.is_none() {
            return;
        }
        // Without the bus, which a scan can have for a moment, it stays as it is.
        if let Ok(bus) = live.session.claim(Purpose::UpdateCar) {
            self.run_update(bus, cx);
        }
    }

    fn run_update(&mut self, mut bus: Claim, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        let Some(update) = &mut live.update else {
            return;
        };

        let plan = update.plan.clone();
        let saved = update.saved.clone();
        let timeouts = self.settings.timeouts;
        let (sender, mut heard) = mpsc::unbounded_channel();
        let running = live.session.spawn(async move {
            let progress = |node, progress| {
                // An error means that the window is gone.
                let _ = sender.send((node, progress));
            };
            plan.run(&mut bus, &saved, &timeouts, progress).await;
        });
        update.running = Some(cx.spawn(async move |this, cx| {
            while let Some((node, progress)) = heard.recv().await {
                let updated = this.update(cx, |this, cx| {
                    if let Phase::Connected(live) = &mut this.phase
                        && let Some(update) = &mut live.update
                    {
                        update.hear(node, progress);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
            let problem = running.await.err().map(|error| error.to_string());
            let _ = this.update(cx, |this, cx| this.update_ended(problem, cx));
        }));
        cx.notify();
    }

    /// `problem` is there when the update did not come to an end by itself.
    fn update_ended(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        let Phase::Connected(live) = &mut self.phase else {
            return;
        };
        let Some(update) = &mut live.update else {
            return;
        };
        update.running = None;
        if let Some(problem) = problem
            && let Some(ecu) = update.ecus.iter_mut().find(|ecu| !ecu.is_done())
        {
            ecu.state = EcuState::Failed(capitalized(format!("{problem}.")));
        }
        live.updates_ended += 1;
        self.scan(cx);
        cx.notify();
    }

    /// Forgets an update that has ended.
    pub fn close_update(&mut self, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase
            && !live.is_updating()
        {
            live.update = None;
            cx.notify();
        }
    }
}
