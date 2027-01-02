//! `manager-cli parameters backup` and `restore`

use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use clap::Args;
use jiff::{Timestamp, Unit};
use manager_core::backup::{Backup as File, Change, Kept, Plan, PlanError};
use manager_core::table::EcuTable;
use parameters::{Parameter, ParameterId, Persistence};
use serde::Serialize;

use super::{Ecu, JsonValue, with_unit};
use crate::connection::Connection;
use crate::node::describe;
use crate::output::{Confirmation, Failure, Output};

/// Write every parameter of an ECU to a file.
///
/// The file has the values that the ECU uses now, also those that are not
/// saved. It is a text that a person can read, and `parameters restore` writes
/// it back. A file that exists is never replaced.
#[derive(Args)]
pub struct Backup {
    #[command(flatten)]
    ecu: Ecu,
    /// The new file, such as vcm.toml.
    file: PathBuf,
}

impl Backup {
    pub async fn run(&self, connection: &Connection, output: &Output) -> Result<BackedUp, Failure> {
        let (ecu, table) = self.ecu.with_table()?;
        let path = self.file.display();
        if self.file.exists() {
            return Err(Failure::failed(format!(
                "{path} exists already, and is not replaced"
            )));
        }

        let date = Timestamp::now()
            .round(Unit::Second)
            .map_err(Failure::failed)?;
        let simulated = connection.is_simulated();
        let (backup, missing) = self
            .ecu
            .with_client(connection, output, async |client, info| {
                if info.unsaved_changes {
                    output.progress(
                        "The ECU has changes that are not saved. The file has the values in use.",
                    );
                }
                Ok(File::take(client, ecu, &table, date, simulated).await?)
            })
            .await?;

        fs::File::create_new(&self.file)
            .and_then(|mut file| {
                file.write_all(backup.to_string().as_bytes())?;
                file.sync_all()
            })
            .map_err(|error| Failure::failed(format!("{path}: {error}")))?;

        Ok(BackedUp {
            node: self.ecu.node.get(),
            name: self.ecu.node.role(),
            file: path.to_string(),
            parameters: backup.len(),
            missing: missing
                .into_iter()
                .map(|(parameter, reason)| Left::new(parameter, reason))
                .collect(),
            title: describe(self.ecu.node),
        })
    }
}

/// Write the parameters in a file back to an ECU.
///
/// Shows first what will change, and asks. The ECU uses the new values at once,
/// and only keeps them with `--save`. A value that the ECU refuses does not stop
/// the others, but nothing is saved then.
///
/// A parameter that the ECU measures itself is not written, and has to be
/// measured again. The file has to be from the same type of ECU.
#[derive(Args)]
pub struct Restore {
    #[command(flatten)]
    ecu: Ecu,
    #[command(flatten)]
    confirmation: Confirmation,
    /// Also make the ECU keep the values, unless it refuses one of them.
    #[arg(long)]
    save: bool,
    /// Also write this live parameter, such as 26 for the odometer of the VCM.
    /// Can be given several times.
    #[arg(long, value_name = "ID")]
    live: Vec<u16>,
    /// Use a file from the other BMS. Its calibration belongs to that board.
    #[arg(long)]
    other_board: bool,
    /// The file from `parameters backup`.
    file: PathBuf,
}

impl Restore {
    pub async fn run(&self, connection: &Connection, output: &Output) -> Result<Restored, Failure> {
        let (ecu, table) = self.ecu.with_table()?;
        let live = self.live(&table)?;
        let path = self.file.display();
        let bad_file = |error: &dyn fmt::Display| Failure::failed(format!("{path}: {error}"));
        let backup: File = fs::read_to_string(&self.file)
            .map_err(|error| bad_file(&error))?
            .parse()
            .map_err(|error| bad_file(&error))?;
        backup
            .check_ecu(ecu)
            .and_then(|()| backup.check_car(connection.is_simulated()))
            .map_err(|error| bad_file(&error))?;
        if backup.is_from_another_board(self.ecu.node) {
            output.confirm(
                self.other_board,
                "--other-board",
                format!(
                    "The file is from {}. Its calibration belongs to that board, and not to {}.",
                    describe(backup.node()),
                    describe(self.ecu.node)
                ),
            )?;
        }

        self.ecu
            .with_client(connection, output, async |client, info| {
                let plan = match backup.plan(client, ecu, &table, &live).await {
                    Ok(plan) => plan,
                    Err(PlanError::File(error)) => return Err(bad_file(&error)),
                    Err(PlanError::Request(error)) => return Err(error.into()),
                };
                let save = self.save && (info.unsaved_changes || !plan.changes.is_empty());
                let mut restored = Restored::new(self.ecu.node, &plan);
                if plan.changes.is_empty() && !save {
                    return Ok(restored);
                }

                self.confirmation
                    .ask(output, self.describe(&backup, &plan, save, connection))?;
                let mut written = 0;
                let results = plan
                    .write(client, |(change, result)| {
                        written += usize::from(result.is_ok());
                        if let Err(reason) = result {
                            output.progress(format!("Refused: {}. {reason}.", name(change)));
                        }
                    })
                    .await
                    .map_err(|error| {
                        Failure::failed(format!(
                            "{error}. Before that {written} of {} values were written, and nothing \
                             was saved",
                            plan.changes.len()
                        ))
                    })?;

                let refused: Vec<_> = results
                    .iter()
                    .filter_map(|(change, result)| {
                        let reason = result.err()?;
                        Some(format!("{}: {reason}", name(change)))
                    })
                    .collect();
                if !refused.is_empty() {
                    return Err(Failure::failed(format!(
                        "{} of {} values were refused, and nothing was saved. The ECU uses the \
                         others until it sleeps or resets. {}",
                        refused.len(),
                        results.len(),
                        refused.join(". ")
                    )));
                }
                if save {
                    client.save().await?;
                }
                restored.saved = save;
                restored.written = plan.changes.iter().map(Row::new).collect();
                Ok(restored)
            })
            .await
    }

    /// The live parameters to write.
    fn live(&self, table: &EcuTable) -> Result<Vec<ParameterId>, Failure> {
        self.live
            .iter()
            .map(|id| {
                let id = ParameterId::new(*id);
                table
                    .get(id)
                    .filter(|parameter| parameter.persistence == Persistence::Live)
                    .map(|_| id)
                    .ok_or_else(|| {
                        Failure::wrong_arguments(format!(
                            "{} has no live parameter {}",
                            describe(self.ecu.node),
                            id.get()
                        ))
                    })
            })
            .collect()
    }

    /// What the command will change.
    fn describe(&self, backup: &File, plan: &Plan, save: bool, connection: &Connection) -> String {
        let header = backup.header();
        let mut text = format!(
            "This writes to {}{} what differs in {}, a file from {} with version {}:",
            describe(self.ecu.node),
            connection.car(),
            self.file.display(),
            header.date,
            header.firmware_version,
        );
        for change in &plan.changes {
            text += &format!("\n  {}: from {}", name(change), from_to(change));
        }
        for (change, why) in &plan.kept {
            text += &format!(
                "\n  Not written, {}: {why}{}. It would go from {}",
                name(change),
                if *why == Kept::Live {
                    format!(", and --live {} writes it", change.parameter.id.get())
                } else {
                    String::new()
                },
                from_to(change)
            );
        }
        text += if save {
            "\nThe ECU uses them at once, and stores every value that it uses."
        } else {
            "\nThe ECU uses them at once. They are not saved."
        };
        text
    }
}

/// Such as `8 "maximum torque forward"`.
fn name(change: &Change) -> String {
    let parameter = change.parameter;
    format!("{} \"{}\"", parameter.id.get(), parameter.name)
}

fn from_to(change: &Change) -> String {
    let unit = change.parameter.unit;
    let from = change.from.map_or("unknown".into(), |value| {
        with_unit(JsonValue::from(value), unit)
    });
    format!("{from} to {}", with_unit(change.to.into(), unit))
}

/// The result of `parameters backup`.
#[derive(Serialize)]
pub struct BackedUp {
    node: u8,
    name: Option<&'static str>,
    file: String,
    /// How many parameters the file has.
    parameters: usize,
    /// The parameters that the ECU gave no value for.
    missing: Vec<Left>,
    #[serde(skip)]
    title: String,
}

/// The result of `parameters restore`.
#[derive(Serialize)]
pub struct Restored {
    node: u8,
    name: Option<&'static str>,
    saved: bool,
    written: Vec<Row>,
    /// What differs from the file and was left as it is.
    not_written: Vec<Left>,
    /// The parameters of the ECU that the file does not have.
    not_in_file: Vec<u16>,
    #[serde(skip)]
    title: String,
}

#[derive(Serialize)]
struct Row {
    id: u16,
    name: &'static str,
    value: JsonValue,
    unit: &'static str,
}

/// A parameter that was left out.
#[derive(Serialize)]
struct Left {
    id: u16,
    name: String,
    reason: String,
}

impl Row {
    fn new(change: &Change) -> Self {
        Self {
            id: change.parameter.id.get(),
            name: change.parameter.name,
            value: change.to.into(),
            unit: change.parameter.unit,
        }
    }
}

impl Left {
    fn new(parameter: &Parameter, reason: impl fmt::Display) -> Self {
        Self {
            id: parameter.id.get(),
            name: parameter.name.into(),
            reason: reason.to_string(),
        }
    }
}

impl Restored {
    fn new(node: boot_protocol::NodeId, plan: &Plan) -> Self {
        let kept = plan
            .kept
            .iter()
            .map(|(change, why)| Left::new(change.parameter, why));
        let unknown = plan.unknown.iter().map(|(id, name)| Left {
            id: *id,
            name: name.clone(),
            reason: "this program does not know it".into(),
        });

        Self {
            node: node.get(),
            name: node.role(),
            saved: false,
            written: Vec::new(),
            not_written: kept.chain(unknown).collect(),
            not_in_file: plan.not_in_file.iter().map(|p| p.id.get()).collect(),
            title: describe(node),
        }
    }
}

impl fmt::Display for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} \"{}\": {}", self.id, self.name, self.reason)
    }
}

impl fmt::Display for BackedUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} parameters of {} are in {}",
            self.parameters, self.title, self.file
        )?;
        self.missing
            .iter()
            .try_for_each(|left| write!(f, "\n  Not in the file: {left}"))
    }
}

impl fmt::Display for Restored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.written.len(), self.saved) {
            (0, false) => write!(f, "Nothing to write to {}", self.title)?,
            (0, true) => write!(f, "{} has stored its parameters", self.title)?,
            (count, true) => write!(
                f,
                "{} has stored its parameters. New values: {count}",
                self.title
            )?,
            (count, false) => write!(
                f,
                "{} uses the values, and loses them when it sleeps or resets. `parameters save` \
                 keeps them. New values: {count}",
                self.title
            )?,
        }
        self.not_written
            .iter()
            .try_for_each(|left| write!(f, "\n  Not written: {left}"))?;
        if !self.not_in_file.is_empty() {
            let ids: Vec<_> = self.not_in_file.iter().map(u16::to_string).collect();
            write!(f, "\n  Not in the file, and unchanged: {}", ids.join(", "))?;
        }
        Ok(())
    }
}
