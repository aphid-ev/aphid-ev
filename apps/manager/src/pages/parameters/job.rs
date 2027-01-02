//! What the page does on the bus, one thing at a time.

use std::error::Error;
use std::path::PathBuf;

use boot_protocol::{EcuType, NodeId};
use jiff::Timestamp;
use manager_core::backup::{Backup, Plan};
use manager_core::client::{Client, RequestError};
use manager_core::session::Claim;
use manager_core::table::EcuTable;
use parameters::{Info, Parameter, ParameterId, Refusal, Value};

/// The ECU that the page is about.
#[derive(Debug, Clone, Copy)]
pub(super) struct Target {
    pub node: NodeId,
    pub ecu: EcuType,
    pub table: EcuTable,
    pub is_simulated: bool,
}

pub(super) enum Job {
    Read,
    Write(&'static Parameter, Value),
    Measure(&'static Parameter),
    Save,
    RestoreDefaults,
    WriteAll(Plan),
    /// Reads what goes into this file.
    BackUp(PathBuf),
    /// Finds what writing this file back would change.
    Compare(FromFile),
}

/// A file that the user has chosen.
#[derive(Clone)]
pub(super) struct FromFile {
    pub name: String,
    pub backup: Backup,
}

/// What the page does when a job is done.
pub(super) enum Next {
    WriteFile(PathBuf, Backup),
    Ask(FromFile, Plan),
}

/// The ECU after a job.
pub(super) struct Outcome {
    pub info: Info,
    /// Every parameter in the table.
    pub values: Vec<(&'static Parameter, Result<Value, Refusal>)>,
    /// What the job has changed.
    pub written: Vec<ParameterId>,
    pub refused: Vec<(ParameterId, Refusal)>,
    pub next: Option<Next>,
}

impl Job {
    /// What the bus is used for meanwhile.
    pub fn purpose(&self) -> &'static str {
        match self {
            Self::Read | Self::BackUp(_) | Self::Compare(_) => "Reading parameters",
            Self::Write(..) | Self::Measure(_) | Self::RestoreDefaults | Self::WriteAll(_) => {
                "Changing parameters"
            }
            Self::Save => "Saving parameters",
        }
    }

    /// The title of the problem when it does not work.
    pub fn failure(&self) -> &'static str {
        match self {
            Self::Read | Self::BackUp(_) | Self::Compare(_) => "The parameters could not be read",
            Self::Write(..) => "It is not certain that the value was changed",
            Self::Measure(_) => "It is not certain that the value was measured",
            Self::Save => "The parameters could not be saved",
            Self::RestoreDefaults => "The defaults could not be restored",
            Self::WriteAll(_) => "Not every value was written",
        }
    }

    /// Does it, and reads everything again. The ECU can have been without power
    /// since the last time, and it can change a value itself.
    pub async fn run(
        self,
        mut bus: Claim,
        target: Target,
    ) -> Result<Outcome, Box<dyn Error + Send + Sync>> {
        let client = &mut Client::new(&mut bus, target.node);
        let mut written = Vec::new();
        let mut refused = Vec::new();
        let mut next = None;
        match self {
            Self::Read => {}
            Self::Write(parameter, value) => match client.write(parameter, value).await {
                Ok(_) => written.push(parameter.id),
                Err(RequestError::Refused { reason, .. }) => refused.push((parameter.id, reason)),
                Err(error) => return Err(error.into()),
            },
            Self::Measure(parameter) => match client.measure(parameter).await {
                Ok(_) => written.push(parameter.id),
                Err(RequestError::Refused { reason, .. }) => refused.push((parameter.id, reason)),
                Err(error) => return Err(error.into()),
            },
            Self::Save => client.save().await?,
            Self::RestoreDefaults => {
                client.restore_defaults().await?;
                let parameters = target.table.parameters().iter();
                written.extend(parameters.map(|parameter| parameter.id));
            }
            Self::WriteAll(plan) => {
                for (change, result) in plan.write(client, |_| {}).await? {
                    match result {
                        Ok(_) => written.push(change.parameter.id),
                        Err(reason) => refused.push((change.parameter.id, reason)),
                    }
                }
            }
            Self::BackUp(path) => {
                let (backup, _) = Backup::take(
                    client,
                    target.ecu,
                    &target.table,
                    Timestamp::now(),
                    target.is_simulated,
                )
                .await?;
                next = Some(Next::WriteFile(path, backup));
            }
            Self::Compare(file) => {
                let plan = file
                    .backup
                    .plan(client, target.ecu, &target.table, &[])
                    .await?;
                next = Some(Next::Ask(file, plan));
            }
        }

        Ok(Outcome {
            info: client.info().await?,
            values: client.read_all(&target.table).await?,
            written,
            refused,
            next,
        })
    }
}
