//! Updates every ECU of the car to the firmware inside the manager, one after
//! the other.
//!
//! [`CarUpdate::plan`] decides what to do from a scan. It is made anew for every
//! run, so a run after an interrupted one goes on with what is left.

use std::time::Duration;

use boot_protocol::{EcuType, NodeId, SemVer};
use jiff::Timestamp;
use parameters::{Parameter, Refusal, Value};
use tokio::time::{Instant, sleep};

use crate::backup::{Backup, Missing};
use crate::bus::Bus;
use crate::client::{Client, RequestError};
use crate::compatibility::Compatibility;
use crate::firmware::Firmware;
use crate::scan::EcuStatus;
use crate::table::EcuTable;
use crate::update::{Image, Step, Timeouts, UpdateError, update};

/// What to do with each ECU, in this order.
#[derive(Debug)]
pub struct CarUpdate<'a> {
    ecus: Vec<Planned<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct Planned<'a> {
    pub node: NodeId,
    pub status: EcuStatus,
    pub action: Action<'a>,
}

#[derive(Debug, Clone, Copy)]
pub enum Action<'a> {
    Install(&'a Image),
    Leave(Reason),
}

/// Why an ECU is not updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    UpToDate,
    /// It has the same version with another table. The user has to choose it.
    Development,
    /// The image is older. The user has to choose it.
    Newer,
    NotChosen,
    /// There is no image for it.
    NoImage,
    /// It is off or cannot be reached.
    NoAnswer,
}

/// The parameters of an ECU from before its update.
#[derive(Debug)]
pub struct Saved {
    pub node: NodeId,
    pub backup: Backup,
    pub missing: Vec<Missing>,
}

/// How it went for one ECU.
#[derive(Debug)]
pub enum Outcome {
    Updated {
        version: SemVer,
        /// These are new in this version and have their default. Empty when the
        /// parameters could not be read before the update.
        new_parameters: Vec<(&'static Parameter, Value)>,
    },
    /// Its version was not known before, and is the same as or newer than that
    /// of the image.
    Left(SemVer),
    /// The ones after it are [`NotStarted`](Self::NotStarted).
    Failed(CarUpdateError),
    NotStarted,
}

#[derive(Debug, thiserror::Error)]
pub enum CarUpdateError {
    #[error(transparent)]
    Update(#[from] UpdateError),
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The bootloader has accepted the image and started it.
    #[error(
        "node {} should have started version {expected}, and {}",
        .node.get(),
        .found.map_or_else(
            || "does not tell its version".to_string(),
            |found| format!("says that it runs {found}"),
        )
    )]
    OtherVersion {
        node: NodeId,
        expected: SemVer,
        found: Option<SemVer>,
    },
}

impl<'a> Planned<'a> {
    /// The image, when the ECU gets it.
    pub fn image(&self) -> Option<&'a Image> {
        match self.action {
            Action::Install(image) => Some(image),
            Action::Leave(_) => None,
        }
    }

    pub fn version(&self) -> Option<SemVer> {
        match self.status {
            EcuStatus::Running { version, .. } => Some(version),
            EcuStatus::Bootloader | EcuStatus::NoAnswer => None,
        }
    }

    /// The image that it gets is older than what it runs. Ask the user about
    /// this alone. A parameter that only the newer firmware has is lost at the
    /// next save.
    pub fn is_downgrade(&self) -> bool {
        self.image()
            .zip(self.version())
            .is_some_and(|(image, version)| image.version() < version)
    }

    /// The table of its parameters, when it can tell their values now.
    fn table(&self) -> Option<(EcuType, EcuTable)> {
        self.version()?;
        let ecu = self.node.ecu()?;
        Some((ecu, EcuTable::of(ecu)?))
    }

    /// It has parameters that cannot be saved, because no application runs.
    pub fn cannot_back_up(&self) -> bool {
        self.status == EcuStatus::Bootloader && self.node.ecu().and_then(EcuTable::of).is_some()
    }

    fn new(
        node: NodeId,
        status: EcuStatus,
        firmware: &'a Firmware,
        chosen: Option<&[NodeId]>,
    ) -> Self {
        let action = match node.ecu() {
            Some(ecu) if chosen.is_none_or(|chosen| chosen.contains(&node)) => {
                Action::new(ecu, &status, firmware, chosen.is_some())
            }
            _ => Action::Leave(Reason::NotChosen),
        };
        Self {
            node,
            status,
            action,
        }
    }
}

impl<'a> Action<'a> {
    fn new(ecu: EcuType, status: &EcuStatus, firmware: &'a Firmware, is_named: bool) -> Self {
        let Some(image) = firmware.image(ecu) else {
            return Self::Leave(Reason::NoImage);
        };
        match Compatibility::of(ecu, status, firmware) {
            Some(Compatibility::Older | Compatibility::OlderMajor | Compatibility::Bootloader) => {
                Self::Install(image)
            }
            Some(Compatibility::Development | Compatibility::Newer | Compatibility::NewerMajor)
                if is_named =>
            {
                Self::Install(image)
            }
            Some(Compatibility::Same) => Self::Leave(Reason::UpToDate),
            Some(Compatibility::Development) => Self::Leave(Reason::Development),
            Some(Compatibility::Newer | Compatibility::NewerMajor) => Self::Leave(Reason::Newer),
            None => Self::Leave(Reason::NoAnswer),
        }
    }
}

impl<'a> CarUpdate<'a> {
    /// How long an ECU may take from the start of its application until it
    /// tells the new version. The main MCU of the VCM tells that of the
    /// supervisor, and first has to hear it.
    const START: Duration = Duration::from_secs(5);

    /// Compares what a scan has found with `firmware`. Without `chosen` it takes
    /// every ECU that is older or has no application. One in `chosen` is updated
    /// unless it is up to date.
    pub fn plan(
        found: &[(NodeId, EcuStatus)],
        firmware: &'a Firmware,
        chosen: Option<&[NodeId]>,
    ) -> Self {
        let status = |node| {
            found
                .iter()
                .find(|(found, _)| *found == node)
                .map_or(EcuStatus::NoAnswer, |(_, status)| *status)
        };
        let main = Planned::new(NodeId::VCM, status(NodeId::VCM), firmware, chosen);
        let mut supervisor = Planned::new(
            NodeId::VCM_SUPERVISOR,
            status(NodeId::VCM_SUPERVISOR),
            firmware,
            chosen,
        );

        // Its frames go through the application of the main MCU, which also
        // tells its version. So it goes first, unless that application is gone.
        let main_runs = main.version().is_some();
        if supervisor.action_is(Reason::NoAnswer)
            && (main_runs || main.image().is_some())
            && let Some(image) = firmware.image(EcuType::VcmSupervisor)
        {
            supervisor.action = Action::Install(image);
        }
        let vcm = if main_runs {
            [supervisor, main]
        } else {
            [main, supervisor]
        };
        let others = [NodeId::FRONT_BMS, NodeId::REAR_BMS, NodeId::DISPLAY]
            .map(|node| Planned::new(node, status(node), firmware, chosen));

        Self {
            ecus: vcm.into_iter().chain(others).collect(),
        }
    }

    pub fn ecus(&self) -> &[Planned<'a>] {
        &self.ecus
    }

    /// The ECUs that get an image.
    pub fn installs(&self) -> impl Iterator<Item = (&Planned<'a>, &'a Image)> {
        self.ecus
            .iter()
            .filter_map(|planned| Some((planned, planned.image()?)))
    }

    /// Reads the parameters of every ECU that will be updated and can tell them.
    /// Put them in files before [`run`](Self::run).
    pub async fn back_up<B: Bus>(
        &self,
        bus: &mut B,
        date: Timestamp,
        simulated: bool,
    ) -> Result<Vec<Saved>, RequestError> {
        let mut saved = Vec::new();
        for (planned, _) in self.installs() {
            if let Some((ecu, table)) = planned.table() {
                let client = &mut Client::new(bus, planned.node);
                let (backup, missing) = Backup::take(client, ecu, &table, date, simulated).await?;
                saved.push(Saved {
                    node: planned.node,
                    backup,
                    missing,
                });
            }
        }
        Ok(saved)
    }

    /// Updates one ECU after the other, and stops at the first failure. `saved`
    /// is what [`back_up`](Self::back_up) has read.
    pub async fn run<B: Bus>(
        &self,
        bus: &mut B,
        saved: &[Saved],
        timeouts: &Timeouts,
        mut progress: impl FnMut(NodeId, Step),
    ) -> Vec<(NodeId, Outcome)> {
        let mut outcomes = Vec::new();
        let mut has_failed = false;
        for (planned, image) in self.installs() {
            let node = planned.node;
            let outcome = if has_failed {
                Outcome::NotStarted
            } else {
                let missing = saved
                    .iter()
                    .find(|saved| saved.node == node)
                    .map_or(&[][..], |saved| &saved.missing);
                planned
                    .update(bus, image, missing, timeouts, |step| progress(node, step))
                    .await
                    .unwrap_or_else(Outcome::Failed)
            };
            has_failed |= matches!(outcome, Outcome::Failed(_));
            outcomes.push((node, outcome));
        }
        outcomes
    }
}

impl Planned<'_> {
    fn action_is(&self, reason: Reason) -> bool {
        matches!(self.action, Action::Leave(other) if other == reason)
    }

    async fn update<B: Bus>(
        &self,
        bus: &mut B,
        image: &Image,
        missing: &[Missing],
        timeouts: &Timeouts,
        progress: impl FnMut(Step),
    ) -> Result<Outcome, CarUpdateError> {
        let node = self.node;
        if self.status == EcuStatus::NoAnswer {
            // The main MCU may tell the version now, after its own update.
            let status = EcuStatus::find(bus, node)
                .await
                .map_err(RequestError::from)?;
            if let EcuStatus::Running { version, .. } = status
                && version >= image.version()
            {
                return Ok(Outcome::Left(version));
            }
        }

        update(bus, node, image, timeouts, progress).await?;
        let version = self.started(bus, image.version()).await?;

        let mut new_parameters = Vec::new();
        for (parameter, reason) in missing {
            if *reason != Refusal::UnknownParameter {
                continue;
            }
            match Client::new(bus, node).read(parameter).await {
                Ok(value) => new_parameters.push((*parameter, value)),
                // This firmware does not have it either.
                Err(RequestError::Refused { .. }) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Outcome::Updated {
            version,
            new_parameters,
        })
    }

    /// Waits until the ECU tells the version that it has got.
    async fn started<B: Bus>(
        &self,
        bus: &mut B,
        expected: SemVer,
    ) -> Result<SemVer, CarUpdateError> {
        const PAUSE: Duration = Duration::from_millis(100);

        let end = Instant::now() + CarUpdate::START;
        let mut found = None;
        while Instant::now() < end {
            match Client::new(bus, self.node).firmware_version().await {
                Ok(version) if version == expected => return Ok(version),
                // The main MCU can still have that of the old supervisor.
                Ok(version) => found = Some(version),
                Err(RequestError::Bus(error)) => return Err(RequestError::from(error).into()),
                Err(_) => {}
            }
            sleep(PAUSE).await;
        }
        Err(CarUpdateError::OtherVersion {
            node: self.node,
            expected,
            found,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, NodeState, SimulatedBus};
    use boot_protocol::MAX_BLOCK_LEN;
    use boot_protocol::image;
    use parameters::{Answer, ParameterId, Request};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const OLD: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };
    const NEW: SemVer = SemVer { patch: 1, ..OLD };
    const NEWEST: SemVer = SemVer { patch: 2, ..OLD };

    /// The order while the main MCU runs.
    const ORDER: [NodeId; 5] = [
        NodeId::VCM_SUPERVISOR,
        NodeId::VCM,
        NodeId::FRONT_BMS,
        NodeId::REAR_BMS,
        NodeId::DISPLAY,
    ];

    fn firmware() -> Firmware {
        let images = [
            EcuType::VcmMain,
            EcuType::VcmSupervisor,
            EcuType::Bms,
            EcuType::Display,
        ]
        .map(|ecu| {
            // Of several blocks, so that an update can stop between two.
            let mut bytes = Node::image(Some(ecu), NEW);
            bytes.resize(3 * MAX_BLOCK_LEN, 0);
            image::seal(&mut bytes).unwrap();
            Image::new(bytes).unwrap()
        });
        Firmware::new(NEW, images)
    }

    fn versions(bus: &SimulatedBus) -> [Option<SemVer>; 5] {
        ORDER.map(|node| bus.node(node).unwrap().running())
    }

    fn nodes(plan: &CarUpdate) -> Vec<NodeId> {
        plan.installs().map(|(planned, _)| planned.node).collect()
    }

    fn updated(outcomes: &[(NodeId, Outcome)]) -> Vec<NodeId> {
        outcomes
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Updated { .. }))
            .map(|(node, _)| *node)
            .collect()
    }

    /// Scans, saves and updates, as a program does. Returns the order too.
    async fn run(bus: &mut SimulatedBus) -> (Vec<(NodeId, Outcome)>, Vec<Saved>, Vec<NodeId>) {
        let firmware = firmware();
        let found = EcuStatus::scan(bus).await.unwrap();
        let plan = CarUpdate::plan(&found, &firmware, None);
        let saved = plan
            .back_up(bus, Timestamp::UNIX_EPOCH, true)
            .await
            .unwrap();
        let mut order = Vec::new();
        let outcomes = plan
            .run(bus, &saved, &Timeouts::default(), |node, _| {
                if order.last() != Some(&node) {
                    order.push(node);
                }
            })
            .await;
        (outcomes, saved, order)
    }

    #[tokio::test(start_paused = true)]
    async fn updates_the_whole_car_with_the_supervisor_first() {
        let mut bus = SimulatedBus::car(OLD);

        let (outcomes, saved, order) = run(&mut bus).await;

        assert_eq!(updated(&outcomes), ORDER);
        assert_eq!(order, ORDER);
        assert_eq!(versions(&bus), [Some(NEW); 5]);
        // Only the VCM has parameters.
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].backup.node(), NodeId::VCM);
        assert_eq!(saved[0].backup.header().firmware_version, "0.1.0");
    }

    #[tokio::test(start_paused = true)]
    async fn does_nothing_when_every_ecu_is_up_to_date() {
        let mut bus = SimulatedBus::car(NEW);
        let firmware = firmware();
        let found = EcuStatus::scan(&mut bus).await.unwrap();
        let sent = bus.sent();

        let plan = CarUpdate::plan(&found, &firmware, None);

        assert!(
            plan.ecus()
                .iter()
                .all(|ecu| ecu.action_is(Reason::UpToDate))
        );
        let (outcomes, ..) = run(&mut bus).await;
        assert!(outcomes.is_empty());
        assert_eq!(bus.sent(), 2 * sent, "it only scans");
    }

    #[tokio::test(start_paused = true)]
    async fn an_interruption_at_any_ecu_is_continued_by_a_second_run() {
        for (index, interrupted) in ORDER.into_iter().enumerate() {
            let mut bus = SimulatedBus::car(OLD);
            bus.node_mut(interrupted)
                .unwrap()
                .lose_power_after_blocks(1);

            let (outcomes, ..) = run(&mut bus).await;

            assert_eq!(updated(&outcomes), ORDER[..index], "{interrupted:?}");
            assert!(matches!(outcomes[index].1, Outcome::Failed(_)));
            assert!(
                outcomes[index + 1..]
                    .iter()
                    .all(|(_, outcome)| matches!(outcome, Outcome::NotStarted))
            );
            for node in &ORDER[index + 1..] {
                // That of the supervisor is only unreachable.
                assert_eq!(bus.node(*node).unwrap().running(), Some(OLD));
            }

            bus.node_mut(interrupted).unwrap().power_on();
            let (outcomes, ..) = run(&mut bus).await;

            assert_eq!(updated(&outcomes), ORDER[index..], "{interrupted:?}");
            assert_eq!(versions(&bus), [Some(NEW); 5], "{interrupted:?}");
        }
    }

    /// Without the main MCU nobody tells the version of the supervisor, and it
    /// cannot be reached either.
    #[tokio::test(start_paused = true)]
    async fn the_main_mcu_goes_first_when_it_has_no_application() {
        for (supervisor, left) in [(OLD, None), (NEW, Some(NEW)), (NEWEST, Some(NEWEST))] {
            let mut bus = SimulatedBus::car(NEW);
            bus.insert(Node::new(NodeId::VCM_SUPERVISOR, supervisor));
            bus.insert(Node::blank(NodeId::VCM));

            let (outcomes, saved, _) = run(&mut bus).await;

            assert_eq!(outcomes[0].0, NodeId::VCM);
            assert_eq!(outcomes[1].0, NodeId::VCM_SUPERVISOR);
            match (&outcomes[1].1, left) {
                (Outcome::Updated { version, .. }, None) => assert_eq!(*version, NEW),
                (Outcome::Left(version), Some(left)) => assert_eq!(*version, left),
                (outcome, _) => panic!("{outcome:?}"),
            }
            assert!(saved.is_empty(), "a bootloader cannot tell the parameters");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn offers_an_update_to_a_supervisor_that_is_not_known() {
        let firmware = firmware();
        let running = EcuStatus::Running {
            version: NEW,
            info: None,
        };
        let plan = |main| {
            CarUpdate::plan(
                &[
                    (NodeId::VCM, main),
                    (NodeId::VCM_SUPERVISOR, EcuStatus::NoAnswer),
                ],
                &firmware,
                None,
            )
        };

        assert_eq!(nodes(&plan(running)), [NodeId::VCM_SUPERVISOR]);
        // It cannot be reached when the whole VCM is off.
        assert_eq!(nodes(&plan(EcuStatus::NoAnswer)), []);
    }

    #[tokio::test(start_paused = true)]
    async fn stops_at_an_ecu_that_refuses_to_reset() {
        let mut bus = SimulatedBus::car(OLD);
        bus.node_mut(NodeId::FRONT_BMS).unwrap().refuse_reset();

        let (outcomes, ..) = run(&mut bus).await;

        assert_eq!(updated(&outcomes), ORDER[..2]);
        let Outcome::Failed(error) = &outcomes[2].1 else {
            panic!("{outcomes:?}");
        };
        let error = error.to_string();
        assert!(
            error.contains("ready mode, with the contactors open"),
            "{error}"
        );
        let front = bus.node(NodeId::FRONT_BMS).unwrap();
        assert_eq!(front.state(), NodeState::Application);
        assert_eq!(front.erases(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_ecu_is_only_changed_when_it_is_chosen() {
        let mut bus = SimulatedBus::car(OLD);
        bus.insert(Node::new(NodeId::DISPLAY, NEWEST));
        let firmware = firmware();
        let found = EcuStatus::scan(&mut bus).await.unwrap();

        let plan = CarUpdate::plan(&found, &firmware, None);
        assert_eq!(nodes(&plan), ORDER[..4]);
        assert!(plan.ecus()[4].action_is(Reason::Newer));
        assert!(!plan.ecus()[4].is_downgrade());

        let chosen = [NodeId::DISPLAY, NodeId::REAR_BMS];
        let plan = CarUpdate::plan(&found, &firmware, Some(&chosen));
        assert_eq!(nodes(&plan), [NodeId::REAR_BMS, NodeId::DISPLAY]);
        assert!(plan.ecus()[0].action_is(Reason::NotChosen));
        assert!(!plan.ecus()[3].is_downgrade());
        assert!(plan.ecus()[4].is_downgrade());
    }

    #[tokio::test(start_paused = true)]
    async fn an_ecu_without_an_image_or_an_answer_is_left() {
        let mut bus = SimulatedBus::car(OLD);
        bus.node_mut(NodeId::REAR_BMS).unwrap().switch_off();
        let found = EcuStatus::scan(&mut bus).await.unwrap();
        let bms = Image::new(Node::image(Some(EcuType::Bms), NEW)).unwrap();
        let firmware = Firmware::new(NEW, [bms]);

        let plan = CarUpdate::plan(&found, &firmware, None);

        assert_eq!(nodes(&plan), [NodeId::FRONT_BMS]);
        assert!(plan.ecus()[1].action_is(Reason::NoImage));
        assert!(plan.ecus()[3].action_is(Reason::NoAnswer));
    }

    #[tokio::test(start_paused = true)]
    async fn tells_which_parameters_are_new() {
        const TORQUE: ParameterId = ParameterId::new(8);
        let mut bus = SimulatedBus::car(OLD);
        let is_new = Arc::new(AtomicBool::new(false));
        let main = bus.node_mut(NodeId::VCM).unwrap();
        main.change_answers(move |answer| match answer {
            Answer::FirmwareVersion(version) => {
                is_new.store(version == NEW, Ordering::Relaxed);
                answer
            }
            Answer::Read { id: TORQUE, .. } if !is_new.load(Ordering::Relaxed) => {
                Answer::refuse(Request::Read(TORQUE), Refusal::UnknownParameter)
            }
            answer => answer,
        });

        let (outcomes, ..) = run(&mut bus).await;

        let Outcome::Updated { new_parameters, .. } = &outcomes[1].1 else {
            panic!("{outcomes:?}");
        };
        let [(parameter, value)] = new_parameters[..] else {
            panic!("{new_parameters:?}");
        };
        assert_eq!(parameter.id, TORQUE);
        assert_eq!(value, parameter.range.default());
    }

    /// The bootloader took the image, and the application says another version.
    #[tokio::test(start_paused = true)]
    async fn stops_when_the_ecu_does_not_run_the_new_version() {
        let mut bus = SimulatedBus::car(OLD);
        bus.node_mut(NodeId::FRONT_BMS)
            .unwrap()
            .change_answers(|answer| match answer {
                Answer::FirmwareVersion(_) => Answer::FirmwareVersion(OLD),
                answer => answer,
            });

        let (outcomes, ..) = run(&mut bus).await;

        assert!(matches!(
            outcomes[2].1,
            Outcome::Failed(CarUpdateError::OtherVersion {
                found: Some(OLD),
                ..
            })
        ));
        assert!(matches!(outcomes[3].1, Outcome::NotStarted));
    }
}
