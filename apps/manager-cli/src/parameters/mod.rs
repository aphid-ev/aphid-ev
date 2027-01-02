//! `manager-cli parameters`

mod file;

use std::fmt;
use std::process::ExitCode;

use boot_protocol::{EcuType, NodeId};
use clap::{Args, Subcommand};
use manager_core::client::Client;
use manager_core::session::Claim;
use manager_core::table::EcuTable;
use parameters::{Access, Info, Parameter, ParameterId, Persistence, Range, Refusal, Value};
use serde::Serialize;

use self::file::{Backup, Restore};
use crate::connection::Connection;
use crate::node::{describe, parse_node};
use crate::output::{Confirmation, Failure, Output};

/// Read and change the parameters of an ECU.
///
/// A value is a whole number in the unit of the parameter. A unit such as
/// 0.01 % means that 500 stands for 5 %.
#[derive(Subcommand)]
pub enum Parameters {
    List(List),
    Read(Read),
    Write(Write),
    Measure(Measure),
    Defaults(Defaults),
    Save(Save),
    Backup(Backup),
    Restore(Restore),
}

impl Parameters {
    pub async fn run(&self, connection: &Connection, output: &Output) -> ExitCode {
        match self {
            Self::List(list) => output.finish(list.run(connection, output).await),
            Self::Read(read) => output.finish(read.run(connection, output).await),
            Self::Write(write) => output.finish(write.run(connection, output).await),
            Self::Measure(measure) => output.finish(measure.run(connection, output).await),
            Self::Defaults(defaults) => output.finish(defaults.run(connection, output).await),
            Self::Save(save) => output.finish(save.run(connection, output).await),
            Self::Backup(backup) => output.finish(backup.run(connection, output).await),
            Self::Restore(restore) => output.finish(restore.run(connection, output).await),
        }
    }
}

/// An ECU with parameters.
#[derive(Args)]
struct Ecu {
    /// The node's ID, see `scan`. Only the VCM, node 0, has parameters so far.
    #[arg(short, long, value_parser = parse_node)]
    node: NodeId,
}

impl Ecu {
    fn table(&self) -> Result<EcuTable, Failure> {
        self.with_table().map(|(_, table)| table)
    }

    /// The type of the ECU and its table.
    fn with_table(&self) -> Result<(EcuType, EcuTable), Failure> {
        self.node
            .ecu()
            .and_then(|ecu| Some((ecu, EcuTable::of(ecu)?)))
            .ok_or_else(|| {
                Failure::wrong_arguments(format!("{} has no parameters", describe(self.node)))
            })
    }

    fn parameter(&self, id: u16) -> Result<&'static Parameter, Failure> {
        self.table()?.get(ParameterId::new(id)).ok_or_else(|| {
            Failure::wrong_arguments(format!("{} has no parameter {id}", describe(self.node)))
        })
    }

    /// Runs `task` with a client for this ECU, and with what the ECU says about
    /// itself. Warns when its firmware has another table.
    async fn with_client<T>(
        &self,
        connection: &Connection,
        output: &Output,
        task: impl AsyncFnOnce(&mut Client<Claim>, Info) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let table = self.table()?;
        let session = connection.open().await?;
        let mut bus = session.claim(format!("Parameters of {}", describe(self.node)))?;
        let mut client = Client::new(&mut bus, self.node);

        let result = match client.info().await {
            Ok(info) => {
                if !table.is_that_of(&info) {
                    output.progress(
                        "The firmware has another parameter table than this program. Some \
                         parameters may be missing or have other limits.",
                    );
                }
                task(&mut client, info).await
            }
            Err(error) => Err(error.into()),
        };
        session.disconnect().await;
        result
    }
}

/// Show every parameter of an ECU, with its value, limits and default.
#[derive(Args)]
pub struct List {
    #[command(flatten)]
    ecu: Ecu,
}

impl List {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Listed, Failure> {
        let table = self.ecu.table()?;
        let (info, values) = self
            .ecu
            .with_client(connection, output, async |client, info| {
                Ok((info, client.read_all(&table).await?))
            })
            .await?;

        Ok(Listed {
            node: self.ecu.node.get(),
            name: self.ecu.node.role(),
            same_table: table.is_that_of(&info),
            unsaved_changes: info.unsaved_changes,
            parameters: values
                .into_iter()
                .map(|(parameter, value)| Row::new(parameter, value))
                .collect(),
            title: describe(self.ecu.node),
        })
    }
}

/// Show one parameter of an ECU.
#[derive(Args)]
pub struct Read {
    #[command(flatten)]
    ecu: Ecu,
    /// The ID of the parameter, see `parameters list`.
    parameter: u16,
}

impl Read {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Row, Failure> {
        let parameter = self.ecu.parameter(self.parameter)?;
        let value = self
            .ecu
            .with_client(connection, output, async |client, _| {
                Ok(client.read(parameter).await?)
            })
            .await?;

        Ok(Row::new(parameter, Ok(value)))
    }
}

/// Change the value of a parameter.
///
/// The ECU uses the new value at once, and loses it when it sleeps or resets.
/// `parameters save` keeps it.
#[derive(Args)]
pub struct Write {
    #[command(flatten)]
    ecu: Ecu,
    #[command(flatten)]
    confirmation: Confirmation,
    /// The ID of the parameter, see `parameters list`.
    parameter: u16,
    /// A whole number in the unit of the parameter, or true or false.
    #[arg(allow_negative_numbers = true)]
    value: String,
}

impl Write {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Row, Failure> {
        let parameter = self.ecu.parameter(self.parameter)?;
        let value = self.parse(&parameter.range)?;
        self.confirmation.ask(
            output,
            format!(
                "This sets \"{}\" in {}{} to {}. The ECU uses it at once.",
                parameter.name,
                describe(self.ecu.node),
                connection.car(),
                with_unit(value.into(), parameter.unit),
            ),
        )?;

        let value = self
            .ecu
            .with_client(connection, output, async |client, _| {
                Ok(client.write(parameter, value).await?)
            })
            .await?;

        Ok(Row::new(parameter, Ok(value)))
    }

    /// Reads the value in the type of the parameter. The ECU checks the limits,
    /// because its firmware may have other ones.
    fn parse(&self, range: &Range) -> Result<Value, Failure> {
        let text = &self.value;
        let (value, kind) = match range {
            Range::Bool { .. } => (text.parse().ok().map(Value::Bool), "true or false"),
            Range::U32 { .. } => (
                text.parse().ok().map(Value::U32),
                "a whole number from 0 and up",
            ),
            Range::I32 { .. } => (text.parse().ok().map(Value::I32), "a whole number"),
        };
        value.ok_or_else(|| {
            Failure::wrong_arguments(format!("\"{text}\" is no value for this parameter: {kind}"))
        })
    }
}

/// Set a parameter to what the ECU measures now.
///
/// For a parameter that cannot be written, such as the two positions of the
/// pedal of the VCM. The ECU measures at once, and only in its safe state. It
/// loses the value when it sleeps or resets. `parameters save` keeps it.
#[derive(Args)]
pub struct Measure {
    #[command(flatten)]
    ecu: Ecu,
    #[command(flatten)]
    confirmation: Confirmation,
    /// The ID of the parameter, see `parameters list`.
    parameter: u16,
}

impl Measure {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Row, Failure> {
        let parameter = self.ecu.parameter(self.parameter)?;
        if parameter.access != Access::Measured {
            return Err(Failure::wrong_arguments(format!(
                "\"{}\" is not measured. `parameters write` changes it",
                parameter.name
            )));
        }
        self.confirmation.ask(
            output,
            format!(
                "This sets \"{}\" in {}{} to what the ECU measures at that moment. Put the pedal, \
                 or what else is measured, in that position first and hold it there. The ECU uses \
                 the value at once.",
                parameter.name,
                describe(self.ecu.node),
                connection.car(),
            ),
        )?;

        let value = self
            .ecu
            .with_client(connection, output, async |client, _| {
                Ok(client.measure(parameter).await?)
            })
            .await?;

        Ok(Row::new(parameter, Ok(value)))
    }
}

/// Put the default of every parameter in use.
///
/// Also in place of what was measured, which has to be measured again. A live
/// parameter, such as the odometer, keeps its value. The ECU does this only in
/// its safe state, and the defaults are not saved. `parameters save` keeps them.
#[derive(Args)]
pub struct Defaults {
    #[command(flatten)]
    ecu: Ecu,
    #[command(flatten)]
    confirmation: Confirmation,
}

impl Defaults {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Restored, Failure> {
        let table = self.ecu.table()?;
        let restored = Restored {
            node: self.ecu.node.get(),
            name: self.ecu.node.role(),
            measure_again: table
                .parameters()
                .iter()
                .filter(|parameter| parameter.access == Access::Measured)
                .map(Measured::from)
                .collect(),
            title: describe(self.ecu.node),
        };
        self.confirmation.ask(
            output,
            format!(
                "This puts the default of every parameter of {}{} in use at once, except the live \
                 ones. The defaults are not saved.{}",
                describe(self.ecu.node),
                connection.car(),
                restored.advice(),
            ),
        )?;

        self.ecu
            .with_client(connection, output, async |client, _| {
                Ok(client.restore_defaults().await?)
            })
            .await?;

        Ok(restored)
    }
}

/// Store the values that an ECU uses now, so that it keeps them.
#[derive(Args)]
pub struct Save {
    #[command(flatten)]
    ecu: Ecu,
    #[command(flatten)]
    confirmation: Confirmation,
}

impl Save {
    async fn run(&self, connection: &Connection, output: &Output) -> Result<Saved, Failure> {
        // Fails before the question for an ECU without parameters.
        self.ecu.table()?;
        self.confirmation.ask(
            output,
            format!(
                "This stores every parameter that {}{} uses now, in place of the stored ones.",
                describe(self.ecu.node),
                connection.car(),
            ),
        )?;

        self.ecu
            .with_client(connection, output, async |client, _| {
                Ok(client.save().await?)
            })
            .await?;

        Ok(Saved {
            node: self.ecu.node.get(),
            name: self.ecu.node.role(),
            title: describe(self.ecu.node),
        })
    }
}

/// The result of `parameters list`.
#[derive(Serialize)]
struct Listed {
    node: u8,
    name: Option<&'static str>,
    /// Whether the firmware and this program have the same table.
    same_table: bool,
    unsaved_changes: bool,
    parameters: Vec<Row>,
    #[serde(skip)]
    title: String,
}

impl fmt::Display for Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let changes = if self.unsaved_changes {
            "unsaved changes"
        } else {
            "no unsaved changes"
        };
        write!(f, "{}, {changes}", self.title)?;
        self.parameters
            .iter()
            .try_for_each(|row| write!(f, "\n  {row}"))
    }
}

/// One parameter, also the result of `parameters read`, `write` and `measure`.
#[derive(Serialize)]
struct Row {
    id: u16,
    name: &'static str,
    /// `null` when the ECU gave none.
    value: Option<JsonValue>,
    /// Why there is no value.
    refused: Option<String>,
    unit: &'static str,
    default: JsonValue,
    min: JsonValue,
    max: JsonValue,
    /// `always`, `safe_state` or `measured`.
    access: &'static str,
    /// `saved` or `live`.
    storage: &'static str,
}

impl Row {
    fn new(parameter: &Parameter, value: Result<Value, Refusal>) -> Self {
        let range = &parameter.range;
        Self {
            id: parameter.id.get(),
            name: parameter.name,
            value: value.ok().map(JsonValue::from),
            refused: value.err().map(|reason| reason.to_string()),
            unit: parameter.unit,
            default: range.default().into(),
            min: range.min().into(),
            max: range.max().into(),
            access: match parameter.access {
                Access::Always => "always",
                Access::SafeState => "safe_state",
                Access::Measured => "measured",
            },
            storage: match parameter.persistence {
                Persistence::Saved => "saved",
                Persistence::Live => "live",
            },
        }
    }
}

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:3} {}: ", self.id, self.name)?;
        match (self.value, &self.refused) {
            (Some(value), _) => f.write_str(&with_unit(value, self.unit))?,
            (None, Some(reason)) => write!(f, "no value, {reason}")?,
            (None, None) => f.write_str("no value")?,
        }
        write!(
            f,
            " (default {}, from {} to {}{})",
            self.default,
            self.min,
            self.max,
            match self.access {
                "safe_state" => ", only in the safe state",
                "measured" => ", only measured",
                _ => "",
            },
        )
    }
}

/// The result of `parameters defaults`.
#[derive(Serialize)]
struct Restored {
    node: u8,
    name: Option<&'static str>,
    /// Their defaults are not right for the car.
    measure_again: Vec<Measured>,
    #[serde(skip)]
    title: String,
}

#[derive(Serialize)]
struct Measured {
    id: u16,
    name: &'static str,
}

impl From<&Parameter> for Measured {
    fn from(parameter: &Parameter) -> Self {
        Self {
            id: parameter.id.get(),
            name: parameter.name,
        }
    }
}

impl Restored {
    /// What to do afterwards, or nothing.
    fn advice(&self) -> String {
        self.measure_again
            .iter()
            .map(|Measured { id, name }| format!("\n  Measure again afterwards: {id} \"{name}\""))
            .collect()
    }
}

impl fmt::Display for Restored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} uses the defaults, and loses them when it sleeps or resets. `parameters save` keeps \
             them.{}",
            self.title,
            self.advice()
        )
    }
}

/// The result of `parameters save`.
#[derive(Serialize)]
struct Saved {
    node: u8,
    name: Option<&'static str>,
    #[serde(skip)]
    title: String,
}

impl fmt::Display for Saved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} has stored its parameters", self.title)
    }
}

/// A number or `true` or `false` in the JSON.
#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
pub enum JsonValue {
    Bool(bool),
    Number(i64),
}

impl From<Value> for JsonValue {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(value) => Self::Bool(value),
            Value::U32(value) => Self::Number(value.into()),
            Value::I32(value) => Self::Number(value.into()),
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
        }
    }
}

/// Such as "1200 mNm", and "500 × 0.01 %" for a unit that starts with a number.
pub fn with_unit(value: JsonValue, unit: &str) -> String {
    match unit.chars().next() {
        None => value.to_string(),
        Some(first) if first.is_ascii_digit() => format!("{value} × {unit}"),
        Some(_) => format!("{value} {unit}"),
    }
}
