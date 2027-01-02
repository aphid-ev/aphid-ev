//! `manager-cli scan`

use std::fmt;

use boot_protocol::{NodeId, SemVer};
use clap::Args;
use manager_core::compatibility::Compatibility;
use manager_core::scan::EcuStatus;
use serde::Serialize;

use crate::connection::Connection;
use crate::node::describe;
use crate::output::Failure;

/// Look for the ECUs of the car and the versions that they run.
///
/// Each version is compared with that of the manager, which says what the
/// manager can do with the ECU.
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

        let scanned = Scanned::new(&found?, manager_core::VERSION);
        if scanned.answered() == 0 {
            return Err(Failure::not_connected(
                "no ECU answered. Check the cable to the car and that the key is on",
            ));
        }
        Ok(scanned)
    }
}

/// The result of the command.
#[derive(Serialize)]
pub struct Scanned {
    manager_version: String,
    /// `false` when there is a breaking change between two of the ECUs.
    fit_together: bool,
    ecus: Vec<Ecu>,
}

/// What is `null` is not known.
#[derive(Serialize)]
struct Ecu {
    node: u8,
    name: Option<&'static str>,
    state: State,
    version: Option<String>,
    /// The version compared with that of the manager.
    compatibility: Option<Compared>,
    protocol_version: Option<u8>,
    /// In hexadecimal.
    fingerprint: Option<String>,
    unsaved_changes: Option<bool>,
    #[serde(skip)]
    title: String,
    #[serde(skip)]
    advice: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Running,
    Bootloader,
    NoAnswer,
}

/// The names of [`Compatibility`] for a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Compared {
    Same,
    Development,
    Older,
    Newer,
    OlderMajor,
    NewerMajor,
    Bootloader,
}

impl From<Compatibility> for Compared {
    fn from(compatibility: Compatibility) -> Self {
        match compatibility {
            Compatibility::Same => Self::Same,
            Compatibility::Development => Self::Development,
            Compatibility::Older => Self::Older,
            Compatibility::Newer => Self::Newer,
            Compatibility::OlderMajor => Self::OlderMajor,
            Compatibility::NewerMajor => Self::NewerMajor,
            Compatibility::Bootloader => Self::Bootloader,
        }
    }
}

impl Scanned {
    fn new(found: &[(NodeId, EcuStatus)], manager: SemVer) -> Self {
        Self {
            manager_version: manager.to_string(),
            fit_together: EcuStatus::fit_together(found),
            ecus: found
                .iter()
                .map(|(node, status)| Ecu::new(*node, *status, manager))
                .collect(),
        }
    }

    fn answered(&self) -> usize {
        self.ecus
            .iter()
            .filter(|ecu| ecu.state != State::NoAnswer)
            .count()
    }
}

impl Ecu {
    fn new(node: NodeId, status: EcuStatus, manager: SemVer) -> Self {
        let compatibility = node
            .ecu()
            .and_then(|ecu| Compatibility::of(ecu, &status, manager));
        let (state, running, info) = match status {
            EcuStatus::Running { version, info } => (State::Running, Some(version), info),
            EcuStatus::Bootloader => (State::Bootloader, None, None),
            EcuStatus::NoAnswer => (State::NoAnswer, None, None),
        };

        Self {
            node: node.get(),
            name: node.role(),
            state,
            version: running.map(|version| version.to_string()),
            compatibility: compatibility.map(Compared::from),
            protocol_version: info.map(|info| info.protocol_version),
            fingerprint: info.map(|info| format!("{:08x}", info.fingerprint)),
            unsaved_changes: info.map(|info| info.unsaved_changes),
            title: describe(node),
            advice: compatibility.map(|compatibility| compatibility.to_string()),
        }
    }
}

impl fmt::Display for Scanned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} of {} ECUs answered. The manager has version {}.",
            self.answered(),
            self.ecus.len(),
            self.manager_version
        )?;
        self.ecus
            .iter()
            .try_for_each(|ecu| write!(f, "\n  {ecu}"))?;
        if !self.fit_together {
            f.write_str(
                "\nWarning: these ECUs do not work together, because there is a breaking change \
                 between their versions. Update the older ones.",
            )?;
        }
        Ok(())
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
        if let Some(advice) = &self.advice {
            write!(f, ". {advice}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn version(major: u8, minor: u8, patch: u8) -> SemVer {
        SemVer {
            major,
            minor,
            patch,
        }
    }

    fn running(version: SemVer) -> EcuStatus {
        EcuStatus::Running {
            version,
            info: None,
        }
    }

    /// The simulated car of the program has the version of the manager in every
    /// ECU, so the other ones are made up here.
    #[test]
    fn says_what_each_version_means_and_warns_when_they_do_not_fit() {
        let scanned = Scanned::new(
            &[
                (NodeId::VCM, running(version(1, 2, 0))),
                (NodeId::FRONT_BMS, running(version(1, 1, 0))),
                (NodeId::REAR_BMS, running(version(0, 9, 0))),
                (NodeId::DISPLAY, EcuStatus::Bootloader),
                (NodeId::VCM_SUPERVISOR, EcuStatus::NoAnswer),
            ],
            version(1, 2, 0),
        );

        let compared: Vec<_> = scanned.ecus.iter().map(|ecu| ecu.compatibility).collect();
        assert_eq!(
            compared,
            [
                Some(Compared::Same),
                Some(Compared::Older),
                Some(Compared::OlderMajor),
                Some(Compared::Bootloader),
                None
            ]
        );
        assert!(!scanned.fit_together);

        let text = scanned.to_string();
        assert!(text.starts_with("4 of 5 ECUs answered. The manager has version 1.2.0.\n"));
        assert!(
            text.contains("version 1.1.0. Older than the manager."),
            "{text}"
        );
        assert!(
            text.contains("in its bootloader. It has no firmware"),
            "{text}"
        );
        assert!(
            text.contains("\nWarning: these ECUs do not work together"),
            "{text}"
        );
    }

    #[test]
    fn does_not_warn_about_a_car_that_fits_together() {
        let found = [
            (NodeId::VCM, running(version(0, 1, 0))),
            (NodeId::DISPLAY, running(version(0, 1, 4))),
        ];

        let scanned = Scanned::new(&found, version(0, 1, 0));

        assert!(scanned.fit_together);
        assert!(!scanned.to_string().contains("Warning"));
    }
}
