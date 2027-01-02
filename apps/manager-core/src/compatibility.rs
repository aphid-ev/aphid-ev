//! What the manager may do with an ECU that runs another version than its own.
//! The section "App and firmware of different versions" on the `parameters`
//! wiki page says the same.

use std::cmp::Ordering;
use std::fmt;

use boot_protocol::{EcuType, SemVer};

use crate::scan::EcuStatus;
use crate::table::EcuTable;

/// An ECU compared with the manager.
///
/// None of these forces an update. An ECU is safe to configure whatever it
/// runs, because the ID of a parameter keeps its meaning for good, and because
/// the ECU checks every value against its own table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    Same,
    /// It has the same version and another parameter table, so one of the two
    /// was built between releases.
    Development,
    Older,
    Newer,
    /// There is a breaking change between them, and the ECU is older.
    OlderMajor,
    /// There is a breaking change between them, and the ECU is newer.
    NewerMajor,
    /// It has no application to compare with.
    Bootloader,
}

impl Compatibility {
    /// Compares an ECU with `manager`, which is [`VERSION`](crate::VERSION).
    /// `None` when the ECU does not answer.
    pub fn of(ecu: EcuType, status: &EcuStatus, manager: SemVer) -> Option<Self> {
        let (version, info) = match status {
            EcuStatus::Running { version, info } => (version, info),
            EcuStatus::Bootloader => return Some(Self::Bootloader),
            EcuStatus::NoAnswer => return None,
        };
        let has_other_table = || {
            EcuTable::of(ecu)
                .zip(info.as_ref())
                .is_some_and(|(table, info)| !table.is_that_of(info))
        };

        Some(
            match (version.cmp(&manager), version.is_compatible_with(manager)) {
                (Ordering::Equal, _) if has_other_table() => Self::Development,
                (Ordering::Equal, _) => Self::Same,
                (Ordering::Less, true) => Self::Older,
                (Ordering::Less, false) => Self::OlderMajor,
                (Ordering::Greater, true) => Self::Newer,
                (Ordering::Greater, false) => Self::NewerMajor,
            },
        )
    }

    /// Whether the plain list of parameters can be shown and changed.
    pub fn has_parameters(self) -> bool {
        match self {
            Self::Same
            | Self::Development
            | Self::Older
            | Self::Newer
            | Self::OlderMajor
            | Self::NewerMajor => true,
            Self::Bootloader => false,
        }
    }

    /// Whether the manager may show live data of the ECU and guide the user
    /// through a procedure such as a calibration. Both read its messages.
    pub fn has_live_data(self) -> bool {
        match self {
            Self::Same | Self::Development | Self::Older | Self::Newer => true,
            Self::OlderMajor | Self::NewerMajor | Self::Bootloader => false,
        }
    }

    /// Whether to offer the firmware that belongs to this manager. The user can
    /// flash an image file in every case.
    pub fn offers_update(self) -> bool {
        match self {
            Self::Older | Self::OlderMajor | Self::Bootloader => true,
            Self::Same | Self::Development | Self::Newer | Self::NewerMajor => false,
        }
    }
}

/// Sentences for the user, with what to do.
impl fmt::Display for Compatibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Same => "Same version as the manager.",
            Self::Development => {
                "Development build: same version as the manager, but another parameter table."
            }
            Self::Older => "Older than the manager. There may be an update.",
            Self::Newer => "Newer than the manager. There may be a newer manager.",
            Self::OlderMajor => {
                "Too old for this manager, which can only show its parameters. Update the ECU."
            }
            Self::NewerMajor => {
                "Too new for this manager, which can only show its parameters. Update the manager."
            }
            Self::Bootloader => "It has no firmware that runs. Flash it.",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, SimulatedBus};
    use boot_protocol::NodeId;

    const fn version(major: u8, minor: u8, patch: u8) -> SemVer {
        SemVer {
            major,
            minor,
            patch,
        }
    }

    const MANAGER: SemVer = version(1, 2, 3);

    /// The VCM with `version`, as a scan finds it.
    async fn vcm(version: SemVer) -> EcuStatus {
        let mut bus = SimulatedBus::new([Node::new(NodeId::VCM, version)]);
        EcuStatus::find(&mut bus, NodeId::VCM).await.unwrap()
    }

    fn compare(status: &EcuStatus, manager: SemVer) -> Compatibility {
        Compatibility::of(EcuType::VcmMain, status, manager).unwrap()
    }

    /// What is allowed: the parameters, the live data and the offer to update.
    fn allowed(compatibility: Compatibility) -> [bool; 3] {
        [
            compatibility.has_parameters(),
            compatibility.has_live_data(),
            compatibility.offers_update(),
        ]
    }

    #[tokio::test(start_paused = true)]
    async fn the_same_version_does_everything() {
        let same = compare(&vcm(MANAGER).await, MANAGER);

        assert_eq!(same, Compatibility::Same);
        assert_eq!(allowed(same), [true, true, false]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_older_version_does_everything_and_is_offered_an_update() {
        for version in [version(1, 2, 2), version(1, 0, 9)] {
            let older = compare(&vcm(version).await, MANAGER);

            assert_eq!(older, Compatibility::Older);
            assert_eq!(allowed(older), [true, true, true]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_version_does_everything_that_the_manager_knows() {
        for version in [version(1, 2, 4), version(1, 10, 0)] {
            let newer = compare(&vcm(version).await, MANAGER);

            assert_eq!(newer, Compatibility::Newer);
            assert_eq!(allowed(newer), [true, true, false]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_major_version_only_has_its_parameters() {
        let older = compare(&vcm(version(0, 9, 9)).await, MANAGER);
        assert_eq!(older, Compatibility::OlderMajor);
        assert_eq!(allowed(older), [true, false, true]);

        // An update from this manager would put an older version in the ECU.
        let newer = compare(&vcm(version(2, 0, 0)).await, MANAGER);
        assert_eq!(newer, Compatibility::NewerMajor);
        assert_eq!(allowed(newer), [true, false, false]);
    }

    #[tokio::test(start_paused = true)]
    async fn below_one_the_minor_version_is_the_major_one() {
        let manager = version(0, 2, 3);

        for (version, expected) in [
            (version(0, 1, 9), Compatibility::OlderMajor),
            (version(0, 2, 0), Compatibility::Older),
            (version(0, 2, 4), Compatibility::Newer),
            (version(0, 3, 0), Compatibility::NewerMajor),
        ] {
            assert_eq!(compare(&vcm(version).await, manager), expected, "{version}");
        }
    }

    #[test]
    fn a_bootloader_only_takes_firmware() {
        let bootloader = compare(&EcuStatus::Bootloader, MANAGER);

        assert_eq!(bootloader, Compatibility::Bootloader);
        assert_eq!(allowed(bootloader), [false, false, true]);
    }

    #[test]
    fn nothing_is_known_about_an_ecu_that_does_not_answer() {
        assert_eq!(
            Compatibility::of(EcuType::Bms, &EcuStatus::NoAnswer, MANAGER),
            None
        );
    }

    #[tokio::test(start_paused = true)]
    async fn another_table_at_the_same_version_is_a_development_build() {
        let other_table = |status| match status {
            EcuStatus::Running {
                version,
                info: Some(mut info),
            } => {
                info.fingerprint ^= 1;
                EcuStatus::Running {
                    version,
                    info: Some(info),
                }
            }
            status => panic!("{status:?}"),
        };

        let status = other_table(vcm(MANAGER).await);
        let development = compare(&status, MANAGER);
        assert_eq!(development, Compatibility::Development);
        assert_eq!(allowed(development), [true, true, false]);

        // The manager has no table for this one to compare with.
        assert_eq!(
            Compatibility::of(EcuType::Bms, &status, MANAGER),
            Some(Compatibility::Same)
        );

        // Another version is expected to have another table.
        let older = other_table(vcm(version(1, 0, 0)).await);
        assert_eq!(compare(&older, MANAGER), Compatibility::Older);
    }
}
