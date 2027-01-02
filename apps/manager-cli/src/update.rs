//! `manager-cli update`

use std::fmt;
use std::path::PathBuf;

use boot_protocol::NodeId;
use clap::Args;
use jiff::Timestamp;
use manager_core::car_update::{
    Action, CarUpdate, CarUpdateError, Outcome, Planned, Progress, Reason,
};
use manager_core::firmware::Firmware;
use manager_core::scan::EcuStatus;
use manager_core::session::{Purpose, Session};
use manager_core::update::Timeouts;
use parameters::{Parameter, Value};
use serde::Serialize;

use crate::connection::Connection;
use crate::flash;
use crate::node::{describe, parse_node};
use crate::output::{Confirmation, Failure, Output};
use crate::parameters::{JsonValue, with_unit};

/// Update the ECUs of the car to the firmware inside this program.
///
/// Shows the version of each ECU and the one inside this program, and asks. It
/// then saves the parameters to files, updates one ECU after the other and
/// stops at the first failure. Run it again to go on with the rest.
///
/// Only a program built with `just manager package` has firmware inside. Use
/// `flash` for an image file. The steps to do at the car are on the bootloader
/// wiki page, under "Updating an ECU in the car".
#[derive(Args)]
pub struct Update {
    /// Update only this node, also when it is newer or a development build. Can
    /// be given several times. `scan` lists the nodes.
    #[arg(short, long = "node", value_name = "NODE", value_parser = parse_node)]
    nodes: Vec<NodeId>,
    /// The directory for the files with the parameters.
    #[arg(long, value_name = "DIRECTORY", default_value = ".")]
    backup: PathBuf,
    #[command(flatten)]
    confirmation: Confirmation,
    /// Also install firmware that is older than that of a node given with
    /// `--node`, without asking.
    #[arg(long)]
    older: bool,
}

/// The result of the command.
#[derive(Serialize)]
pub struct Updated {
    ecus: Vec<Ecu>,
}

#[derive(Serialize)]
struct Ecu {
    node: u8,
    name: Option<&'static str>,
    result: EcuResult,
    /// Before the command. `null` when the ECU did not tell it.
    previous_version: Option<String>,
    /// Now.
    version: Option<String>,
    /// The file with the parameters from before the update.
    backup: Option<String>,
    /// These are new in this version and have their default. `null` when it is
    /// not known, because the parameters could not be read before.
    new_parameters: Option<Vec<NewParameter>>,
    #[serde(skip)]
    title: String,
}

/// What became of an ECU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum EcuResult {
    Updated,
    UpToDate,
    Development,
    Newer,
    NotChosen,
    NoFirmware,
    NoAnswer,
}

#[derive(Serialize)]
struct NewParameter {
    id: u16,
    name: &'static str,
    value: JsonValue,
    unit: &'static str,
}

/// Something that the user has to say yes to.
struct Question {
    is_confirmed: bool,
    flag: &'static str,
    text: String,
}

impl Update {
    pub async fn run(&self, connection: &Connection, output: &Output) -> Result<Updated, Failure> {
        let firmware = Firmware::embedded();
        self.check(firmware)?;

        let session = connection.open().await?;
        let result = self.update(&session, firmware, connection, output).await;
        session.disconnect().await;
        result
    }

    /// Finds what cannot work, before it connects.
    fn check(&self, firmware: &Firmware) -> Result<(), Failure> {
        if firmware.images().is_empty() {
            return Err(Failure::failed(
                "this program has no firmware inside. `just manager package` builds one that has, \
                 and `flash` takes an image file",
            ));
        }
        for node in &self.nodes {
            let Some(ecu) = node.ecu() else {
                return Err(Failure::wrong_arguments(format!(
                    "{} is not an ECU of the car",
                    describe(*node)
                )));
            };
            if firmware.image(ecu).is_none() {
                return Err(Failure::failed(format!(
                    "this program has no firmware for {}",
                    describe(*node)
                )));
            }
        }
        if !self.backup.is_dir() {
            return Err(Failure::failed(format!(
                "{} is not a directory",
                self.backup.display()
            )));
        }
        Ok(())
    }

    async fn update(
        &self,
        session: &Session,
        firmware: &Firmware,
        connection: &Connection,
        output: &Output,
    ) -> Result<Updated, Failure> {
        let found = {
            let mut bus = session.claim("Looking for the ECUs")?;
            EcuStatus::scan(&mut bus).await?
        };
        let chosen = (!self.nodes.is_empty()).then_some(&self.nodes[..]);
        let plan = CarUpdate::plan(&found, firmware, chosen);
        self.check_answers(&plan)?;

        let mut result = Updated::new(&plan);
        if plan.installs().next().is_none() {
            return Ok(result);
        }
        for question in self.questions(&plan, connection) {
            output.confirm(question.is_confirmed, question.flag, question.text)?;
        }

        let mut bus = session.claim(Purpose::UpdateCar)?;
        let saved = plan
            .back_up(&mut bus, Timestamp::now(), connection.is_simulated())
            .await
            .map_err(|error| {
                Failure::from(error).map_message(|error| {
                    format!("the parameters could not be saved, so nothing was updated: {error}")
                })
            })?;
        for saved in &saved {
            let file = saved
                .write_to(&self.backup)
                .map_err(|error| {
                    Failure::failed(format!(
                        "the parameters could not be saved in {}, so nothing was updated: {error}",
                        self.backup.display()
                    ))
                })?
                .display()
                .to_string();
            output.progress(format!(
                "The parameters of {} are in {file}.",
                describe(saved.node)
            ));
            result.ecu(saved.node).backup = Some(file);
        }

        let mut outcomes = Vec::new();
        plan.run(&mut bus, &saved, &Timeouts::default(), |node, progress| {
            let step = match progress {
                Progress::Step(step) => step,
                Progress::Ended(outcome) => return outcomes.push((node, outcome)),
            };
            // A scan would let the application start before the update.
            let retry = format!("Run `flash --node {}`", node.get());
            let text = flash::Progress::new(node, retry).text(step);
            output.progress(format!("{}: {text}", describe(node)));
        })
        .await;
        result.finish(outcomes)
    }

    /// An ECU that the user has named has to be there, and otherwise any.
    fn check_answers(&self, plan: &CarUpdate) -> Result<(), Failure> {
        let has_no_answer = |ecu: &Planned| matches!(ecu.action, Action::Leave(Reason::NoAnswer));
        if let Some(ecu) = plan
            .ecus()
            .iter()
            .find(|ecu| self.nodes.contains(&ecu.node) && has_no_answer(ecu))
        {
            return Err(Failure::not_connected(format!(
                "{} does not answer, and nothing was changed",
                describe(ecu.node)
            )));
        }
        if plan
            .ecus()
            .iter()
            .all(|ecu| ecu.status == EcuStatus::NoAnswer)
        {
            return Err(Failure::not_connected(
                "no ECU answered. Check the cable to the car and that the key is on",
            ));
        }
        Ok(())
    }

    /// What to ask. An older image has a question of its own, which `--yes` does
    /// not answer.
    fn questions(&self, plan: &CarUpdate, connection: &Connection) -> Vec<Question> {
        let mut questions = vec![Question {
            is_confirmed: self.confirmation.is_given(),
            flag: "--yes",
            text: self.describe(plan, connection),
        }];
        for (ecu, image) in plan.installs().filter(|(ecu, _)| ecu.is_downgrade()) {
            questions.push(Question {
                is_confirmed: self.older,
                flag: "--older",
                text: format!(
                    "{} gets version {}, which is older than its own{}. A parameter that only the \
                     newer firmware has is lost the next time that the parameters are saved.",
                    describe(ecu.node),
                    image.version(),
                    ecu.version()
                        .map_or(String::new(), |version| format!(" {version}")),
                ),
            });
        }
        questions
    }

    /// What the command will change.
    fn describe(&self, plan: &CarUpdate, connection: &Connection) -> String {
        let mut text = format!("This updates the ECUs{}, in this order:", connection.car());
        for (ecu, image) in plan.installs() {
            text += &format!(
                "\n  {}: {}, gets version {}",
                describe(ecu.node),
                status(ecu),
                image.version()
            );
        }
        let left: Vec<_> = plan
            .ecus()
            .iter()
            .filter_map(|ecu| match ecu.action {
                Action::Install(_) | Action::InstallIfOlder(_) => None,
                Action::Leave(reason) => Some((ecu, EcuResult::from(reason))),
            })
            .collect();
        if !left.is_empty() {
            text += "\nThese stay as they are:";
        }
        for (ecu, reason) in left {
            text += &format!("\n  {}: {}{reason}", describe(ecu.node), version(ecu));
        }

        text += &format!(
            "\nThe parameters are first saved to files in {}.",
            self.backup.display()
        );
        for (ecu, _) in plan.installs() {
            if ecu.cannot_back_up() {
                text += &format!(
                    "\n{} is in its bootloader and cannot tell its parameters, so they are not \
                     saved to a file. The update does not change them.",
                    describe(ecu.node)
                );
            }
            if let EcuStatus::Running {
                info: Some(info), ..
            } = ecu.status
                && info.unsaved_changes
            {
                text += &format!(
                    "\n{} has changed parameters that are not saved. It loses the changes, and \
                     the file has them.",
                    describe(ecu.node)
                );
            }
        }
        text += "\nThe car has to be out of ready mode, with the contactors open. Connect the \
                 computer to a charger, and keep the 12 V battery charged.";
        text
    }
}

fn status(ecu: &Planned) -> String {
    match ecu.status {
        EcuStatus::Running { version, .. } => format!("version {version}"),
        EcuStatus::Bootloader => "in its bootloader".into(),
        EcuStatus::NoAnswer => "version unknown".into(),
    }
}

/// The version as the start of a sentence, when it is known.
fn version(ecu: &Planned) -> String {
    ecu.version()
        .map_or(String::new(), |version| format!("version {version}, "))
}

impl From<Reason> for EcuResult {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::UpToDate => Self::UpToDate,
            Reason::Development => Self::Development,
            Reason::Newer => Self::Newer,
            Reason::NotChosen => Self::NotChosen,
            Reason::NoImage => Self::NoFirmware,
            Reason::NoAnswer => Self::NoAnswer,
        }
    }
}

impl fmt::Display for EcuResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Updated => "updated",
            Self::UpToDate => "up to date",
            Self::Development => {
                "a development build with another parameter table. Choose it with --node to \
                 update it"
            }
            Self::Newer => {
                "newer than the firmware in this program. Choose it with --node to install that"
            }
            Self::NotChosen => "not chosen",
            Self::NoFirmware => "this program has no firmware for it",
            Self::NoAnswer => "no answer",
        })
    }
}

impl From<&(&'static Parameter, Value)> for NewParameter {
    fn from((parameter, value): &(&'static Parameter, Value)) -> Self {
        Self {
            id: parameter.id.get(),
            name: parameter.name,
            value: (*value).into(),
            unit: parameter.unit,
        }
    }
}

impl From<CarUpdateError> for Failure {
    fn from(error: CarUpdateError) -> Self {
        match error {
            CarUpdateError::Update(error) => error.into(),
            CarUpdateError::Request(error) => error.into(),
            CarUpdateError::OtherVersion { .. } => Self::failed(error),
        }
    }
}

impl Updated {
    /// Everything that is left as it is has its result already.
    fn new(plan: &CarUpdate) -> Self {
        let ecus = plan
            .ecus()
            .iter()
            .map(|ecu| {
                let version = ecu.version().map(|version| version.to_string());
                Ecu {
                    node: ecu.node.get(),
                    name: ecu.node.role(),
                    result: match ecu.action {
                        Action::Install(_) | Action::InstallIfOlder(_) => EcuResult::Updated,
                        Action::Leave(reason) => reason.into(),
                    },
                    previous_version: version.clone(),
                    version,
                    backup: None,
                    new_parameters: None,
                    title: describe(ecu.node),
                }
            })
            .collect();
        Self { ecus }
    }

    fn ecu(&mut self, node: NodeId) -> &mut Ecu {
        self.ecus
            .iter_mut()
            .find(|ecu| ecu.node == node.get())
            .expect("the plan has every ECU")
    }

    fn finish(mut self, outcomes: Vec<(NodeId, Outcome)>) -> Result<Self, Failure> {
        let mut done = Vec::new();
        let mut left = Vec::new();
        let mut failure = None;
        for (node, outcome) in outcomes {
            match outcome {
                Outcome::Updated {
                    version,
                    new_parameters,
                } => {
                    let ecu = self.ecu(node);
                    ecu.version = Some(version.to_string());
                    if ecu.backup.is_some() {
                        ecu.new_parameters =
                            Some(new_parameters.iter().map(NewParameter::from).collect());
                    }
                    done.push(describe(node));
                }
                Outcome::Left(version) => {
                    let ecu = self.ecu(node);
                    ecu.version = Some(version.to_string());
                    ecu.result = EcuResult::UpToDate;
                    done.push(describe(node));
                }
                Outcome::Failed(error) => {
                    failure = Some((node, Failure::from(error)));
                    left.push(describe(node));
                }
                Outcome::NotStarted => left.push(describe(node)),
            }
        }

        let Some((node, failure)) = failure else {
            return Ok(self);
        };
        let done = if done.is_empty() {
            "none".into()
        } else {
            done.join(", ")
        };
        let files: String = self
            .ecus
            .iter()
            .filter_map(|ecu| {
                let file = ecu.backup.as_ref()?;
                Some(format!(". The parameters of {} are in {file}", ecu.title))
            })
            .collect();
        Err(failure.map_message(|error| {
            format!(
                "{}: {error}. Up to date: {done}. Not updated: {}{files}. Run the command again to \
                 go on with the rest",
                describe(node),
                left.join(", ")
            )
        }))
    }
}

impl fmt::Display for Updated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let updated = self
            .ecus
            .iter()
            .filter(|ecu| ecu.result == EcuResult::Updated)
            .count();
        match updated {
            0 => f.write_str("there is nothing to update.")?,
            1 => f.write_str("1 ECU was updated.")?,
            _ => write!(f, "{updated} ECUs were updated.")?,
        }
        self.ecus.iter().try_for_each(|ecu| write!(f, "\n  {ecu}"))
    }
}

impl fmt::Display for Ecu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.title)?;
        if let Some(version) = &self.version {
            write!(f, "version {version}, ")?;
        }
        write!(f, "{}", self.result)?;
        if self.result == EcuResult::Updated
            && let Some(previous) = &self.previous_version
        {
            write!(f, " from {previous}")?;
        }
        if let Some(file) = &self.backup {
            write!(f, ". Its parameters from before are in {file}")?;
        }
        for parameter in self.new_parameters.iter().flatten() {
            write!(
                f,
                "\n    New parameter {} \"{}\" has its default, {}",
                parameter.id,
                parameter.name,
                with_unit(parameter.value, parameter.unit)
            )?;
        }
        Ok(())
    }
}

/// A build for the tests has no firmware inside, so these give it some instead
/// of running the program.
#[cfg(test)]
mod tests {
    use super::*;
    use boot_protocol::{EcuType, SemVer};
    use clap::Parser;
    use manager_core::simulation::{Node, NodeState, SimulatedBus, Simulation};
    use manager_core::update::Image;

    const OLD: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };
    const NEW: SemVer = SemVer { patch: 1, ..OLD };
    const NEWEST: SemVer = SemVer { patch: 2, ..OLD };

    #[derive(Parser)]
    struct Program {
        #[command(flatten)]
        connection: Connection,
        #[command(flatten)]
        update: Update,
    }

    /// A command with an empty directory for the files, which ends with the test.
    struct Test {
        program: Program,
        directory: PathBuf,
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    impl Test {
        fn new(name: &str, arguments: &[&str]) -> Self {
            let directory = std::env::temp_dir()
                .join(format!("manager-cli-update-{name}-{}", std::process::id()));
            std::fs::create_dir(&directory).unwrap();
            let backup = directory.to_str().unwrap();
            let fixed = ["update", "--simulate", "--backup", backup];
            Self {
                program: Program::parse_from(fixed.iter().chain(arguments)),
                directory,
            }
        }

        async fn run(&self, car: &Simulation) -> Result<Updated, Failure> {
            let Program { connection, update } = &self.program;
            let firmware = firmware();
            update.check(&firmware)?;
            let session = Session::simulate(car).await.unwrap();
            let output = Output::new(false, true);
            let result = update
                .update(&session, &firmware, connection, &output)
                .await;
            session.disconnect().await;
            result
        }

        fn files(&self) -> Vec<String> {
            std::fs::read_dir(&self.directory)
                .unwrap()
                .map(|file| file.unwrap().file_name().into_string().unwrap())
                .collect()
        }
    }

    fn firmware() -> Firmware {
        let images = [EcuType::VcmMain, EcuType::VcmSupervisor, EcuType::Bms]
            .map(|ecu| Image::new(Node::image(Some(ecu), NEW)).unwrap());
        Firmware::new(NEW, images)
    }

    fn results(updated: &Updated) -> Vec<(u8, EcuResult)> {
        updated
            .ecus
            .iter()
            .map(|ecu| (ecu.node, ecu.result))
            .collect()
    }

    fn message(result: Result<Updated, Failure>) -> String {
        let failure = result.err().expect("it has to fail");
        serde_json::to_value(failure).unwrap()["message"]
            .as_str()
            .unwrap()
            .into()
    }

    #[tokio::test]
    async fn updates_the_car_and_then_has_nothing_to_do() {
        let car = Simulation::new(SimulatedBus::car(OLD));
        let test = Test::new("car", &["--yes"]);

        let updated = test.run(&car).await.unwrap();

        assert_eq!(
            results(&updated),
            [
                (4, EcuResult::Updated),
                (0, EcuResult::Updated),
                (1, EcuResult::Updated),
                (2, EcuResult::Updated),
                (3, EcuResult::NoFirmware),
            ]
        );
        let text = updated.to_string();
        assert!(text.starts_with("4 ECUs were updated.\n"), "{text}");
        assert!(text.contains("version 0.1.1, updated from 0.1.0"), "{text}");
        let files = test.files();
        assert_eq!(files.len(), 1, "only the VCM has parameters");
        assert!(files[0].starts_with("vcm-2"), "{files:?}");
        let file = std::fs::read_to_string(test.directory.join(&files[0])).unwrap();
        assert!(file.contains("firmware_version = \"0.1.0\""), "{file}");

        let again = test.run(&car).await.unwrap();
        assert!(again.to_string().starts_with("there is nothing to update."));
        assert_eq!(test.files().len(), 1);
    }

    #[tokio::test]
    async fn a_failure_says_what_is_done_and_the_next_run_goes_on() {
        let mut bus = SimulatedBus::car(OLD);
        let front = bus.node_mut(NodeId::FRONT_BMS).unwrap();
        front.fail_writes();
        let car = Simulation::new(bus);
        let test = Test::new("failure", &["--yes"]);

        let message = message(test.run(&car).await);

        for part in [
            "node 1 (Front BMS): Program block refused",
            "Up to date: node 4 (VCM supervisor MCU), node 0 (",
            "Not updated: node 1 (Front BMS), node 2 (Rear BMS). The parameters of node 0",
            "Run the command again",
        ] {
            assert!(message.contains(part), "{part}: {message}");
        }

        car.with_bus(|bus| {
            let front = bus.node(NodeId::FRONT_BMS).unwrap();
            assert_eq!(front.state(), NodeState::Bootloader);
            bus.insert(Node::blank(NodeId::FRONT_BMS));
            bus.node_mut(NodeId::FRONT_BMS).unwrap().power_on();
        });
        let updated = test.run(&car).await.unwrap();
        assert_eq!(
            results(&updated)[..4],
            [
                (4, EcuResult::UpToDate),
                (0, EcuResult::UpToDate),
                (1, EcuResult::Updated),
                (2, EcuResult::Updated),
            ]
        );
    }

    /// Asking needs a terminal, so this looks at the questions.
    #[test]
    fn an_older_image_is_not_confirmed_by_yes() {
        let running = |version| EcuStatus::Running {
            version,
            info: None,
        };
        let found = [
            (NodeId::VCM, running(OLD)),
            (NodeId::FRONT_BMS, running(NEWEST)),
        ];
        let firmware = firmware();
        let questions = |arguments: &[&str]| {
            let test = Test::new("questions", arguments);
            let Program { connection, update } = &test.program;
            let plan = CarUpdate::plan(&found, &firmware, Some(&update.nodes));
            update.questions(&plan, connection)
        };

        let asked = questions(&["--yes", "-n", "0"]);
        assert_eq!(asked.len(), 1);
        assert!(asked[0].is_confirmed);
        assert!(asked[0].text.contains("keep the 12 V battery charged"));

        let asked = questions(&["--yes", "-n", "0", "-n", "1"]);
        assert_eq!(asked.len(), 2);
        assert!(!asked[1].is_confirmed);
        assert_eq!(asked[1].flag, "--older");
        assert!(asked[1].text.contains("older than its own 0.1.2"));
        assert!(asked[1].text.contains("is lost the next time"));

        assert!(questions(&["--older", "-n", "1"])[1].is_confirmed);
    }

    #[test]
    fn says_that_a_bootloader_cannot_tell_the_parameters() {
        let firmware = firmware();
        let test = Test::new("bootloader", &[]);
        let Program { connection, update } = &test.program;
        let found = [(NodeId::VCM, EcuStatus::Bootloader)];
        let plan = CarUpdate::plan(&found, &firmware, None);

        let text = update.describe(&plan, connection);

        assert!(text.contains("cannot tell its parameters"), "{text}");
        assert!(
            text.contains("in its bootloader, gets version 0.1.1"),
            "{text}"
        );
        assert!(
            text.contains("node 3 (Display): this program has no"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_chosen_ecu_has_to_be_there() {
        let mut bus = SimulatedBus::car(OLD);
        bus.remove(NodeId::REAR_BMS);
        let car = Simulation::new(bus);

        let test = Test::new("absent", &["--yes", "-n", "2"]);
        assert!(message(test.run(&car).await).contains("does not answer"));

        for (node, text) in [("3", "no firmware for node 3"), ("9", "not an ECU")] {
            let test = Test::new(&format!("node-{node}"), &["--yes", "-n", node]);
            let message = message(test.run(&car).await);
            assert!(message.contains(text), "{message}");
        }
    }
}
