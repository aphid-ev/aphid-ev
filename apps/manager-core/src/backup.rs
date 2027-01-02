//! The parameters of an ECU in a text file, and how they are written back. A
//! board that is replaced, or a memory that is damaged, loses its calibration
//! otherwise.

use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::str::FromStr;

use boot_protocol::{EcuType, NodeId, SemVer};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Unit};
use parameters::{Access, Info, Parameter, ParameterId, Persistence, Range, Refusal, Value};
use serde::{Deserialize, Serialize};

use crate::bus::Bus;
use crate::client::{Client, RequestError};
use crate::table::EcuTable;

/// The values that an ECU used at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    node: NodeId,
    ecu: EcuType,
    header: Header,
    entries: Vec<Entry>,
}

/// What a file says about itself, apart from its ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub date: Timestamp,
    pub firmware_version: String,
    /// Of the parameter table in the firmware, in hexadecimal.
    pub fingerprint: String,
    /// The values are not those of a real ECU.
    #[serde(default)]
    pub simulated: bool,
}

/// The layout of the file.
#[derive(Serialize, Deserialize)]
struct File {
    node: u8,
    /// For the reader. The node says which ECU it is.
    #[serde(default)]
    ecu: String,
    #[serde(flatten)]
    header: Header,
    #[serde(default, rename = "parameter")]
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    id: u16,
    /// For the reader. The ID says which parameter it is.
    #[serde(default)]
    name: String,
    value: FileValue,
    unit: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum FileValue {
    Bool(bool),
    Number(i64),
}

/// Why a file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadBackup {
    #[error("it is no file with parameters: {0}")]
    Format(String),
    #[error("node {0} is no ECU of the car")]
    UnknownNode(u8),
    #[error("parameter {0} is in it twice")]
    Repeated(u16),
    #[error("parameter {id} cannot have the value {value} {unit}")]
    Value {
        id: u16,
        value: String,
        unit: String,
    },
    #[error("it is from the {}, and these are the parameters of the {}", .file.name(), .ecu.name())]
    OtherEcu { file: EcuType, ecu: EcuType },
    #[error("it is from the simulated car, and is not written to a real ECU")]
    Simulated,
}

impl From<Value> for FileValue {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(value) => Self::Bool(value),
            Value::U32(value) => Self::Number(value.into()),
            Value::I32(value) => Self::Number(value.into()),
        }
    }
}

impl FileValue {
    /// In the type of `range`. The ECU checks the limits, because its firmware
    /// may have other ones.
    fn in_type_of(self, range: &Range) -> Option<Value> {
        match (range, self) {
            (Range::Bool { .. }, Self::Bool(value)) => Some(Value::Bool(value)),
            (Range::U32 { .. }, Self::Number(value)) => value.try_into().ok().map(Value::U32),
            (Range::I32 { .. }, Self::Number(value)) => value.try_into().ok().map(Value::I32),
            (Range::Bool { .. }, Self::Number(_))
            | (Range::U32 { .. } | Range::I32 { .. }, Self::Bool(_)) => None,
        }
    }
}

impl fmt::Display for FileValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
        }
    }
}

/// A parameter without a value in a [`Backup`], and why the ECU gave none.
pub type Missing = (&'static Parameter, Refusal);

impl Backup {
    /// Reads every parameter in `table` from the ECU of `client`. Also returns
    /// those that have no value. The file has the whole second of `date`.
    pub async fn take<B: Bus>(
        client: &mut Client<'_, B>,
        ecu: EcuType,
        table: &EcuTable,
        date: Timestamp,
        simulated: bool,
    ) -> Result<(Self, Vec<Missing>), RequestError> {
        let version: SemVer = client.firmware_version().await?;
        let info: Info = client.info().await?;
        let mut entries = Vec::new();
        let mut missing = Vec::new();
        for (parameter, value) in client.read_all(table).await? {
            match value {
                Ok(value) => entries.push(Entry {
                    id: parameter.id.get(),
                    name: parameter.name.into(),
                    value: value.into(),
                    unit: parameter.unit.into(),
                }),
                Err(reason) => missing.push((parameter, reason)),
            }
        }

        let backup = Self {
            node: client.node(),
            ecu,
            header: Header {
                date: date.round(Unit::Second).unwrap_or(date),
                firmware_version: version.to_string(),
                fingerprint: format!("{:08x}", info.fingerprint),
                simulated,
            },
            entries,
        };
        Ok((backup, missing))
    }

    pub fn node(&self) -> NodeId {
        self.node
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// A name for the file that no other backup has, such as
    /// `front-bms-2027-01-02-141005.toml`. The time is that of the computer.
    pub fn file_name(&self) -> String {
        let ecu = self.node.name().unwrap_or("ecu").to_lowercase();
        let date = self.header.date.to_zoned_datetime(TimeZone::system());
        format!(
            "{}-{}.toml",
            ecu.replace(' ', "-"),
            date.strftime("%Y-%m-%d-%H%M%S")
        )
    }

    /// Writes the file, and does not replace one that exists.
    pub fn write_new(&self, path: &Path) -> io::Result<()> {
        let mut file = fs::File::create_new(path)?;
        file.write_all(self.to_string().as_bytes())?;
        file.sync_all()
    }

    /// How many parameters have a value.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Refuses a file from another type of ECU. [`plan`](Self::plan) checks this
    /// too.
    pub fn check_ecu(&self, ecu: EcuType) -> Result<(), BadBackup> {
        if self.ecu == ecu {
            Ok(())
        } else {
            Err(BadBackup::OtherEcu {
                file: self.ecu,
                ecu,
            })
        }
    }

    /// Refuses made-up values for a real car. Call this before connecting.
    pub fn check_car(&self, is_simulated: bool) -> Result<(), BadBackup> {
        if self.header.simulated && !is_simulated {
            return Err(BadBackup::Simulated);
        }
        Ok(())
    }

    /// Whether the values are those of the other BMS. Its calibration belongs to
    /// its own board, so ask the user first.
    pub fn is_from_another_board(&self, node: NodeId) -> bool {
        self.node != node
    }

    /// Compares the values with those that the ECU of `client` uses now, and
    /// changes nothing. `live` has the live parameters to write too.
    pub async fn plan<B: Bus>(
        &self,
        client: &mut Client<'_, B>,
        ecu: EcuType,
        table: &EcuTable,
        live: &[ParameterId],
    ) -> Result<Plan, PlanError> {
        self.check_ecu(ecu)?;
        // All of them first, so that a mistake in the file is found before the
        // ECU is asked.
        let wanted = self
            .entries
            .iter()
            .map(|entry| entry.value_in(table))
            .collect::<Result<Vec<_>, _>>()?;

        let in_use = client.read_all(table).await?;
        let mut plan = Plan::default();
        for (entry, wanted) in self.entries.iter().zip(wanted) {
            let Some((parameter, to)) = wanted else {
                plan.unknown.push((entry.id, entry.name.clone()));
                continue;
            };
            let from = in_use
                .iter()
                .find(|(other, _)| other.id == parameter.id)
                .map_or(Err(Refusal::UnknownParameter), |(_, value)| *value);
            if from == Ok(to) {
                continue;
            }

            let change = Change {
                parameter,
                from: from.ok(),
                to,
            };
            let kept = if from == Err(Refusal::UnknownParameter) {
                Some(Kept::NotInFirmware)
            } else if parameter.access == Access::Measured {
                Some(Kept::Measured)
            } else if parameter.persistence == Persistence::Live && !live.contains(&parameter.id) {
                Some(Kept::Live)
            } else {
                None
            };
            match kept {
                Some(why) => plan.kept.push((change, why)),
                None => plan.changes.push(change),
            }
        }
        plan.not_in_file = in_use
            .iter()
            .filter(|(_, value)| *value != Err(Refusal::UnknownParameter))
            .map(|(parameter, _)| *parameter)
            .filter(|parameter| {
                !self
                    .entries
                    .iter()
                    .any(|entry| entry.id == parameter.id.get())
            })
            .collect();
        Ok(plan)
    }
}

impl Entry {
    /// The parameter and its value, or `None` when `table` does not have it.
    fn value_in(&self, table: &EcuTable) -> Result<Option<(&'static Parameter, Value)>, BadBackup> {
        let Some(parameter) = table.get(ParameterId::new(self.id)) else {
            return Ok(None);
        };

        self.value
            .in_type_of(&parameter.range)
            .filter(|_| self.unit == parameter.unit)
            .map(|value| Some((parameter, value)))
            .ok_or_else(|| BadBackup::Value {
                id: self.id,
                value: self.value.to_string(),
                unit: self.unit.clone(),
            })
    }
}

/// The text of the file.
impl fmt::Display for Backup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = File {
            node: self.node.get(),
            ecu: self.ecu.name().into(),
            header: self.header.clone(),
            entries: self.entries.clone(),
        };
        let text = toml::to_string(&file).map_err(|_| fmt::Error)?;
        write!(
            f,
            "# The parameters that an ECU used, from the manager. Each value is in the unit\n\
             # below it. A unit such as 0.01 % means that 500 stands for 5 %.\n\n{text}"
        )
    }
}

impl FromStr for Backup {
    type Err = BadBackup;

    fn from_str(text: &str) -> Result<Self, BadBackup> {
        let file: File =
            toml::from_str(text).map_err(|error| BadBackup::Format(error.to_string()))?;
        let (node, ecu) = NodeId::new(file.node)
            .and_then(|node| Some((node, node.ecu()?)))
            .ok_or(BadBackup::UnknownNode(file.node))?;
        for (index, entry) in file.entries.iter().enumerate() {
            if file.entries[..index]
                .iter()
                .any(|other| other.id == entry.id)
            {
                return Err(BadBackup::Repeated(entry.id));
            }
        }

        Ok(Self {
            node,
            ecu,
            header: file.header,
            entries: file.entries,
        })
    }
}

/// Why there is no [`Plan`].
#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error(transparent)]
    File(#[from] BadBackup),
    #[error(transparent)]
    Request(#[from] RequestError),
}

/// A value of the file that differs from the one in use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    pub parameter: &'static Parameter,
    /// `None` when the ECU does not know it, such as an odometer that it could
    /// not load.
    pub from: Option<Value>,
    pub to: Value,
}

/// Why a value of the file is not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The ECU changes it itself, and the user has not named it.
    Live,
    /// Only the ECU can set it, by measuring it again.
    Measured,
    NotInFirmware,
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Live => "the ECU changes it itself",
            Self::Measured => "it can only be measured, so measure it again",
            Self::NotInFirmware => "the firmware does not have it",
        })
    }
}

/// What writing a [`Backup`] back would do. A value that the ECU already uses is
/// not in it.
#[derive(Debug, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// These differ too, and are not written.
    pub kept: Vec<(Change, Kept)>,
    /// The ID and the name of what this program has no parameter for.
    pub unknown: Vec<(u16, String)>,
    /// These keep the value that they have. A newer table has some.
    pub not_in_file: Vec<&'static Parameter>,
}

/// What the ECU did with one change: the value that it uses now, or why not.
pub type Written = (Change, Result<Value, Refusal>);

impl Plan {
    /// Also writes a live parameter that differs, because the user has named it.
    pub fn include_live(&mut self, id: ParameterId) {
        let kept = self
            .kept
            .iter()
            .position(|(change, why)| *why == Kept::Live && change.parameter.id == id);
        if let Some(index) = kept {
            self.changes.push(self.kept.remove(index).0);
        }
    }

    /// Writes the changes. The ECU uses them at once, and they are not saved.
    ///
    /// A refusal does not stop the rest. Two values that have to fit together,
    /// such as the start and the end of a range, can be refused in one order and
    /// not in the other. Such a value is tried again after the others.
    ///
    /// `progress` is told the result of each change. When this fails, those it
    /// was told about have been written.
    pub async fn write<B: Bus>(
        &self,
        client: &mut Client<'_, B>,
        mut progress: impl FnMut(&Written),
    ) -> Result<Vec<Written>, RequestError> {
        let mut results = Vec::with_capacity(self.changes.len());
        let mut waiting = self.changes.clone();
        loop {
            let mut conflicts = Vec::new();
            let tried = waiting.len();
            for change in waiting {
                let result = match client.write(change.parameter, change.to).await {
                    Ok(value) => Ok(value),
                    Err(RequestError::Refused {
                        reason: Refusal::Conflict,
                        ..
                    }) => {
                        conflicts.push(change);
                        continue;
                    }
                    Err(RequestError::Refused { reason, .. }) => Err(reason),
                    Err(error) => return Err(error),
                };
                progress(&(change, result));
                results.push((change, result));
            }

            if conflicts.is_empty() {
                return Ok(results);
            }
            if conflicts.len() == tried {
                for change in conflicts {
                    let refused = (change, Err(Refusal::Conflict));
                    progress(&refused);
                    results.push(refused);
                }
                return Ok(results);
            }
            waiting = conflicts;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, SimulatedBus};
    use parameters::{Answer, Request, Table};

    const VERSION: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };
    const REST: u16 = 1;
    const TORQUE: u16 = 8;
    const START: u16 = 9;
    const END: u16 = 10;
    const ODOMETER: u16 = 26;

    fn table() -> EcuTable {
        EcuTable::of(EcuType::VcmMain).unwrap()
    }

    fn parameter(id: u16) -> &'static Parameter {
        table().get(ParameterId::new(id)).unwrap()
    }

    async fn take(bus: &mut SimulatedBus) -> Backup {
        let mut vcm = Client::new(bus, NodeId::VCM);
        let date = "2027-01-02T13:10:05.25Z".parse().unwrap();
        let (backup, missing) = Backup::take(&mut vcm, EcuType::VcmMain, &table(), date, true)
            .await
            .unwrap();
        assert_eq!(missing, []);
        backup
    }

    /// A file from the simulated car, in which `values` are changed.
    async fn file(values: &[(u16, FileValue)]) -> Backup {
        let mut backup = take(&mut SimulatedBus::car(VERSION)).await;
        for (id, value) in values {
            let mut entries = backup.entries.iter_mut();
            entries.find(|entry| entry.id == *id).unwrap().value = *value;
        }
        backup.to_string().parse().unwrap()
    }

    async fn plan(backup: &Backup, bus: &mut SimulatedBus, live: &[u16]) -> Plan {
        let live: Vec<_> = live.iter().copied().map(ParameterId::new).collect();
        let mut vcm = Client::new(bus, NodeId::VCM);
        backup
            .plan(&mut vcm, EcuType::VcmMain, &table(), &live)
            .await
            .unwrap()
    }

    fn ids(changes: &[Change]) -> Vec<u16> {
        changes.iter().map(|c| c.parameter.id.get()).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn the_file_has_every_parameter_and_can_be_read_again() {
        let backup = take(&mut SimulatedBus::car(VERSION)).await;

        let text = backup.to_string();

        for line in [
            "node = 0",
            "ecu = \"VCM main\"",
            "date = \"2027-01-02T13:10:05Z\"",
            "firmware_version = \"0.1.0\"",
            "simulated = true",
            "id = 26",
            "name = \"odometer\"",
            "unit = \"km\"",
        ] {
            assert!(text.lines().any(|other| other == line), "{line}\n{text}");
        }
        assert_eq!(backup.len(), table().parameters().len());
        assert_eq!(text.parse(), Ok(backup));
    }

    #[tokio::test(start_paused = true)]
    async fn writes_only_what_differs() {
        let backup = file(&[(TORQUE, FileValue::Number(1000))]).await;
        let mut bus = SimulatedBus::car(VERSION);

        let plan = plan(&backup, &mut bus, &[]).await;
        assert_eq!(ids(&plan.changes), [TORQUE]);
        assert_eq!(
            plan.changes[0].from,
            Some(parameter(TORQUE).range.default())
        );
        assert!(plan.kept.is_empty() && plan.unknown.is_empty() && plan.not_in_file.is_empty());

        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let written = plan.write(&mut vcm, |_| {}).await.unwrap();
        assert_eq!(written, [(plan.changes[0], Ok(plan.changes[0].to))]);
        // Saving is another step.
        assert!(vcm.info().await.unwrap().unsaved_changes);
    }

    #[tokio::test(start_paused = true)]
    async fn a_live_and_a_measured_parameter_are_not_written() {
        let backup = file(&[
            (REST, FileValue::Number(1234)),
            (ODOMETER, FileValue::Number(5000)),
        ])
        .await;
        let mut bus = SimulatedBus::car(VERSION);

        let kept: Vec<_> = plan(&backup, &mut bus, &[])
            .await
            .kept
            .iter()
            .map(|(change, why)| (change.parameter.id.get(), *why))
            .collect();
        assert_eq!(kept, [(REST, Kept::Measured), (ODOMETER, Kept::Live)]);

        // After the user has seen it.
        let mut named = plan(&backup, &mut bus, &[]).await;
        named.include_live(ParameterId::new(REST));
        named.include_live(ParameterId::new(ODOMETER));
        assert_eq!(ids(&named.changes), [ODOMETER]);
        assert_eq!(named.kept.len(), 1);

        // Naming it helps for a live one only.
        let plan = plan(&backup, &mut bus, &[REST, ODOMETER]).await;
        assert_eq!(ids(&plan.changes), [ODOMETER]);
        assert_eq!(plan.kept.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_value_does_not_stop_the_rest() {
        let backup = file(&[
            (TORQUE, FileValue::Number(i32::MAX.into())),
            (14, FileValue::Number(1)),
        ])
        .await;
        let mut bus = SimulatedBus::car(VERSION);
        bus.node_mut(NodeId::VCM)
            .unwrap()
            .change_answers(|answer| match answer {
                Answer::Written { id, .. } if id == ParameterId::new(14) => {
                    Answer::refuse(Request::Write { id, bits: 0 }, Refusal::NotInSafeState)
                }
                answer => answer,
            });

        let plan = plan(&backup, &mut bus, &[]).await;
        let mut told = Vec::new();
        let written = plan
            .write(&mut Client::new(&mut bus, NodeId::VCM), |result| {
                told.push(*result);
            })
            .await
            .unwrap();

        let results: Vec<_> = written.iter().map(|(_, result)| *result).collect();
        assert_eq!(results[0], Err(Refusal::OutOfBounds));
        assert!(results[1].is_err());
        assert_eq!(told, written);
    }

    /// The new start is above the old end, so the VCM refuses it at first.
    #[tokio::test(start_paused = true)]
    async fn values_that_fit_together_are_written_in_an_order_that_works() {
        let (Value::U32(start), Value::U32(end)) = (
            parameter(START).range.default(),
            parameter(END).range.default(),
        ) else {
            panic!("the speeds have another type");
        };
        let mut bus = SimulatedBus::car(VERSION);
        {
            // Both lower than in the file.
            let mut vcm = Client::new(&mut bus, NodeId::VCM);
            vcm.write(parameter(START), parameter(START).range.min())
                .await
                .unwrap();
            vcm.write(parameter(END), Value::U32(start - 1))
                .await
                .unwrap();
        }
        let backup = file(&[]).await;

        let plan = plan(&backup, &mut bus, &[]).await;
        assert_eq!(ids(&plan.changes), [START, END]);
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let written = plan.write(&mut vcm, |_| {}).await.unwrap();

        assert_eq!(written.len(), 2);
        assert!(
            written.iter().all(|(_, result)| result.is_ok()),
            "{written:?}"
        );
        assert_eq!(vcm.read(parameter(END)).await.unwrap(), Value::U32(end));
    }

    /// A value that never fits ends the tries.
    #[tokio::test(start_paused = true)]
    async fn a_lasting_conflict_is_refused() {
        let Value::U32(end) = parameter(END).range.default() else {
            panic!("the speed has another type");
        };
        let backup = file(&[(START, FileValue::Number(i64::from(end) + 1))]).await;
        let mut bus = SimulatedBus::car(VERSION);

        let plan = plan(&backup, &mut bus, &[]).await;
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let written = plan.write(&mut vcm, |_| {}).await.unwrap();

        assert_eq!(written, [(plan.changes[0], Err(Refusal::Conflict))]);
    }

    /// The older firmware had a parameter that is gone, and not the newer ones.
    #[tokio::test(start_paused = true)]
    async fn a_file_from_an_older_table_is_written_as_far_as_it_goes() {
        let mut backup = file(&[(TORQUE, FileValue::Number(1000))]).await;
        backup.entries.retain(|entry| entry.id <= TORQUE);
        backup.entries.push(Entry {
            id: 900,
            name: "gone".into(),
            value: FileValue::Bool(true),
            unit: String::new(),
        });
        backup.header.fingerprint = "00000001".into();
        let backup: Backup = backup.to_string().parse().unwrap();

        let plan = plan(&backup, &mut SimulatedBus::car(VERSION), &[]).await;

        assert_eq!(ids(&plan.changes), [TORQUE]);
        assert_eq!(plan.unknown, [(900, "gone".to_string())]);
        assert_eq!(
            plan.not_in_file.len(),
            table().parameters().len() - usize::from(TORQUE)
        );
    }

    /// The other way around: the ECU has the older firmware.
    #[tokio::test(start_paused = true)]
    async fn a_parameter_that_the_firmware_does_not_have_is_not_written() {
        let parameters = [*parameter(TORQUE), {
            Parameter {
                id: ParameterId::new(900),
                name: "new",
                ..*parameter(TORQUE)
            }
        }];
        let newer = EcuTable::from(&*Box::leak(Box::new(Table::new(parameters))));
        let mut backup = file(&[]).await;
        backup.entries.retain(|entry| entry.id == TORQUE);
        backup.entries.push(Entry {
            id: 900,
            ..backup.entries[0].clone()
        });
        let mut bus = SimulatedBus::car(VERSION);

        let plan = backup
            .plan(
                &mut Client::new(&mut bus, NodeId::VCM),
                EcuType::VcmMain,
                &newer,
                &[],
            )
            .await
            .unwrap();

        assert!(plan.changes.is_empty() && plan.not_in_file.is_empty());
        assert_eq!(plan.kept[0].1, Kept::NotInFirmware);
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_from_another_type_of_ecu_is_refused() {
        let text = file(&[]).await.to_string().replace("node = 0", "node = 1");
        let backup: Backup = text.parse().unwrap();
        let mut bus = SimulatedBus::car(VERSION);

        let result = backup
            .plan(
                &mut Client::new(&mut bus, NodeId::VCM),
                EcuType::VcmMain,
                &table(),
                &[],
            )
            .await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "it is from the BMS, and these are the parameters of the VCM main"
        );
        assert_eq!(bus.sent(), 0);
        // For a BMS it is a file of the same type, from one of the two boards.
        assert!(backup.is_from_another_board(NodeId::REAR_BMS));
        assert!(!backup.is_from_another_board(NodeId::FRONT_BMS));
    }

    #[tokio::test(start_paused = true)]
    async fn made_up_values_do_not_go_to_a_real_car() {
        let simulated = file(&[]).await;
        let text = simulated.to_string();
        let real: Backup = text.replace("simulated = true\n", "").parse().unwrap();

        assert_eq!(simulated.check_car(false), Err(BadBackup::Simulated));
        assert_eq!(simulated.check_car(true), Ok(()));
        assert_eq!(real.check_car(false), Ok(()));
        // A real one can be tried on the simulated car.
        assert_eq!(real.check_car(true), Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_mistake_in_the_file_is_found_before_anything_is_sent() {
        let text = file(&[]).await.to_string();
        let parse = |text: &str| text.parse::<Backup>().unwrap_err();
        assert!(matches!(parse("no toml"), BadBackup::Format(_)));
        assert_eq!(
            parse(&text.replace("node = 0", "node = 9")),
            BadBackup::UnknownNode(9)
        );
        assert_eq!(
            parse(&text.replace("id = 9\n", "id = 8\n")),
            BadBackup::Repeated(8)
        );

        for changed in [
            file(&[(TORQUE, FileValue::Bool(true))]).await,
            file(&[(ODOMETER, FileValue::Number(-1))]).await,
            text.replace("unit = \"km\"", "unit = \"m\"")
                .parse()
                .unwrap(),
        ] {
            let mut bus = SimulatedBus::car(VERSION);
            let mut vcm = Client::new(&mut bus, NodeId::VCM);
            let result = changed
                .plan(&mut vcm, EcuType::VcmMain, &table(), &[])
                .await;
            assert!(matches!(
                result,
                Err(PlanError::File(BadBackup::Value { .. }))
            ));
            assert_eq!(bus.sent(), 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_value_that_the_ecu_does_not_know_is_told() {
        let mut bus = SimulatedBus::car(VERSION);
        let forget = |node: &mut Node| {
            node.change_answers(|answer| match answer {
                Answer::Read { id, .. } if id == ParameterId::new(ODOMETER) => {
                    Answer::refuse(Request::Read(id), Refusal::NotKnown)
                }
                answer => answer,
            });
        };
        forget(bus.node_mut(NodeId::VCM).unwrap());
        let mut vcm = Client::new(&mut bus, NodeId::VCM);

        let (backup, missing) = Backup::take(
            &mut vcm,
            EcuType::VcmMain,
            &table(),
            Timestamp::UNIX_EPOCH,
            true,
        )
        .await
        .unwrap();

        assert_eq!(missing, [(parameter(ODOMETER), Refusal::NotKnown)]);
        assert_eq!(backup.len(), table().parameters().len() - 1);

        // Writing it back can repair that.
        let backup = file(&[(ODOMETER, FileValue::Number(5000))]).await;
        let plan = plan(&backup, &mut bus, &[ODOMETER]).await;
        assert_eq!(plan.changes[0].from, None);
    }
}
