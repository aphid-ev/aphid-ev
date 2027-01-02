//! `manager-cli scan`

use std::fmt;

use boot_protocol::NodeId;
use clap::Args;
use manager_core::scan::EcuStatus;
use serde::Serialize;

use crate::connection::Connection;
use crate::node::{describe, version};
use crate::output::Failure;

/// Look for the ECUs of the car and the versions that they run.
///
/// An ECU that sleeps may need a second scan, because the first one wakes it.
#[derive(Args)]
pub struct Scan {}

impl Scan {
    pub async fn run(&self, connection: &Connection) -> Result<Scanned, Failure> {
        let session = connection.open().await?;
        let mut bus = session.claim("Looking for the ECUs")?;
        let found = EcuStatus::scan(&mut bus).await;
        session.disconnect().await;

        let ecus: Vec<_> = found?
            .into_iter()
            .map(|(node, status)| Ecu::new(node, status))
            .collect();
        if ecus.iter().all(|ecu| ecu.state == State::NoAnswer) {
            return Err(Failure::not_connected(
                "no ECU answered. Check the cable to the car and that the key is on",
            ));
        }
        Ok(Scanned { ecus })
    }
}

/// The result of the command.
#[derive(Serialize)]
pub struct Scanned {
    ecus: Vec<Ecu>,
}

/// What is `null` is not known.
#[derive(Serialize)]
struct Ecu {
    node: u8,
    name: Option<&'static str>,
    state: State,
    version: Option<String>,
    protocol_version: Option<u8>,
    /// In hexadecimal.
    fingerprint: Option<String>,
    unsaved_changes: Option<bool>,
    #[serde(skip)]
    title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Running,
    Bootloader,
    NoAnswer,
}

impl Ecu {
    fn new(node: NodeId, status: EcuStatus) -> Self {
        let (state, running, info) = match status {
            EcuStatus::Running { version, info } => (State::Running, Some(version), info),
            EcuStatus::Bootloader => (State::Bootloader, None, None),
            EcuStatus::NoAnswer => (State::NoAnswer, None, None),
        };

        Self {
            node: node.get(),
            name: node.role(),
            state,
            version: running.map(version),
            protocol_version: info.map(|info| info.protocol_version),
            fingerprint: info.map(|info| format!("{:08x}", info.fingerprint)),
            unsaved_changes: info.map(|info| info.unsaved_changes),
            title: describe(node),
        }
    }
}

impl fmt::Display for Scanned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let answered = self
            .ecus
            .iter()
            .filter(|ecu| ecu.state != State::NoAnswer)
            .count();
        write!(f, "{answered} of {} ECUs answered", self.ecus.len())?;
        self.ecus.iter().try_for_each(|ecu| write!(f, "\n  {ecu}"))
    }
}

impl fmt::Display for Ecu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.title)?;
        match self.state {
            State::Running => {
                let version = self.version.as_deref().unwrap_or("unknown");
                write!(f, "version {version}")?;
            }
            State::Bootloader => f.write_str("in its bootloader")?,
            State::NoAnswer => f.write_str("no answer, version unknown")?,
        }
        if let (Some(protocol), Some(fingerprint)) = (self.protocol_version, &self.fingerprint) {
            write!(
                f,
                ", parameter protocol {protocol}, parameter table {fingerprint}"
            )?;
        }
        if self.unsaved_changes == Some(true) {
            f.write_str(", unsaved changes")?;
        }
        Ok(())
    }
}
