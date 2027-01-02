//! Finds out which ECUs are on the bus and what they run.

use boot_protocol::{NodeId, SemVer};
use parameters::Info;
use tokio::time::Instant;

use crate::bus::{Bus, BusError};
use crate::client::{Client, RequestError};
use crate::update::Probe;

/// What an ECU said when it was looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcuStatus {
    /// It runs its application.
    Running {
        version: SemVer,
        /// `None` for the supervisor of the VCM. The main MCU only answers for
        /// its version.
        info: Option<Info>,
    },
    /// It waits for firmware.
    Bootloader,
    /// It is off, asleep or not there, or its firmware does not tell its version.
    /// The supervisor of the VCM also has no answer when the main MCU does not
    /// run or does not hear it.
    NoAnswer,
}

impl EcuStatus {
    /// Looks for every ECU of the car, one after the other. The first request
    /// wakes the ones that sleep, so only one of them is waited for.
    pub async fn scan<B: Bus>(bus: &mut B) -> Result<Vec<(NodeId, Self)>, BusError> {
        let ecus = (0..=u8::MAX)
            .map_while(NodeId::new)
            .filter(|node| node.ecu().is_some());

        let begin = Instant::now();
        let mut found = Vec::new();
        for node in ecus {
            found.push((node, Self::ask(Client::woken_at(bus, node, begin)).await?));
        }
        Ok(found)
    }

    /// Looks for one ECU, and wakes it if it sleeps.
    pub async fn find<B: Bus>(bus: &mut B, node: NodeId) -> Result<Self, BusError> {
        Self::ask(Client::new(bus, node)).await
    }

    async fn ask<B: Bus>(mut client: Client<'_, B>) -> Result<Self, BusError> {
        match client.firmware_version().await {
            Ok(version) => {
                let info = match client.info().await {
                    Ok(info) => Some(info),
                    Err(RequestError::Bus(error)) => return Err(error),
                    Err(_) => None,
                };
                return Ok(Self::Running { version, info });
            }
            Err(RequestError::Bus(error)) => return Err(error),
            Err(_) => {}
        }

        Ok(if Self::is_in_bootloader(client).await? {
            Self::Bootloader
        } else {
            Self::NoAnswer
        })
    }

    /// Whether the ECUs that run work together. They do not when there is a
    /// breaking change between two of them.
    pub fn fit_together(found: &[(NodeId, Self)]) -> bool {
        let mut versions = found.iter().filter_map(|(_, status)| match status {
            Self::Running { version, .. } => Some(version),
            Self::Bootloader | Self::NoAnswer => None,
        });

        versions.next().is_none_or(|first| {
            // Being compatible is the same for every pair, so one is enough.
            versions.all(|version| version.is_compatible_with(*first))
        })
    }

    async fn is_in_bootloader<B: Bus>(client: Client<'_, B>) -> Result<bool, BusError> {
        let (bus, node) = client.into_parts();
        for _ in 0..Client::<B>::ATTEMPTS {
            let deadline = Instant::now() + Client::<B>::ANSWER_TIMEOUT;
            bus.send_until(deadline, &[Probe::frame(node)]).await?;
            while let Some(frame) = bus.receive_until(deadline).await? {
                if Probe::is_answer(&frame) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, NodeState, SimulatedBus};
    use parameters::PROTOCOL_VERSION;
    use std::time::Duration;

    const VERSION: SemVer = SemVer {
        major: 1,
        minor: 2,
        patch: 3,
    };

    async fn status(bus: &mut SimulatedBus, node: NodeId) -> EcuStatus {
        EcuStatus::find(bus, node).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn finds_every_ecu_of_the_car() {
        let mut bus = SimulatedBus::car(VERSION);

        let found = EcuStatus::scan(&mut bus).await.unwrap();

        let nodes: Vec<_> = found.iter().map(|(node, _)| node.get()).collect();
        assert_eq!(nodes, [0, 1, 2, 3, 4]);
        for (node, status) in found {
            let EcuStatus::Running { version, info } = status else {
                panic!("{node:?}: {status:?}");
            };
            assert_eq!(version, VERSION);
            assert_eq!(info.is_none(), node == NodeId::VCM_SUPERVISOR);
            if let Some(info) = info {
                assert_eq!(info.protocol_version, PROTOCOL_VERSION);
                assert!(!info.unsaved_changes);
            }
        }
    }

    /// The bootloader of one ECU must not be taken for that of the next, because
    /// its answer does not say who sent it.
    #[tokio::test(start_paused = true)]
    async fn tells_a_bootloader_from_an_ecu_that_is_off() {
        let mut bus = SimulatedBus::car(VERSION);
        bus.insert(Node::blank(NodeId::FRONT_BMS));
        bus.node_mut(NodeId::REAR_BMS).unwrap().switch_off();
        bus.remove(NodeId::DISPLAY);

        let found = EcuStatus::scan(&mut bus).await.unwrap();

        assert_eq!(found[1].1, EcuStatus::Bootloader);
        assert_eq!(found[2].1, EcuStatus::NoAnswer);
        assert_eq!(found[3].1, EcuStatus::NoAnswer);
        let blank = bus.node(NodeId::FRONT_BMS).unwrap();
        assert_eq!((blank.state(), blank.erases()), (NodeState::Bootloader, 0));
    }

    /// The first scan finds them, and it does not wait for each of them.
    #[tokio::test(start_paused = true)]
    async fn wakes_the_ecus_that_sleep() {
        let mut bus = SimulatedBus::car(VERSION);
        let asleep = [NodeId::FRONT_BMS, NodeId::REAR_BMS, NodeId::DISPLAY];
        for node in asleep {
            bus.node_mut(node).unwrap().sleep();
        }

        let found = EcuStatus::scan(&mut bus).await.unwrap();

        for (node, status) in found {
            assert!(
                matches!(status, EcuStatus::Running { .. }),
                "{node:?}: {status:?}"
            );
        }
    }

    /// With a wait of 1 s for the first one and 0.6 s for each.
    #[tokio::test(start_paused = true)]
    async fn a_car_without_power_is_scanned_in_a_few_seconds() {
        let begin = Instant::now();
        EcuStatus::scan(&mut SimulatedBus::new([])).await.unwrap();

        assert!(
            begin.elapsed() < Duration::from_secs(4),
            "{:?}",
            begin.elapsed()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_supervisor_is_found_through_the_main_mcu() {
        let mut bus = SimulatedBus::car(VERSION);
        bus.insert(Node::blank(NodeId::VCM_SUPERVISOR));
        assert_eq!(
            status(&mut bus, NodeId::VCM_SUPERVISOR).await,
            EcuStatus::Bootloader
        );

        bus.insert(Node::blank(NodeId::VCM));
        assert_eq!(status(&mut bus, NodeId::VCM).await, EcuStatus::Bootloader);
        assert_eq!(
            status(&mut bus, NodeId::VCM_SUPERVISOR).await,
            EcuStatus::NoAnswer
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ecus_with_a_breaking_change_between_them_do_not_fit_together() {
        let mut bus = SimulatedBus::car(VERSION);
        let patched = SemVer {
            patch: 9,
            ..VERSION
        };
        bus.insert(Node::new(NodeId::DISPLAY, patched));
        bus.insert(Node::blank(NodeId::FRONT_BMS));
        let found = EcuStatus::scan(&mut bus).await.unwrap();
        assert!(EcuStatus::fit_together(&found));

        let next = SemVer {
            major: 2,
            ..VERSION
        };
        bus.insert(Node::new(NodeId::REAR_BMS, next));
        let found = EcuStatus::scan(&mut bus).await.unwrap();
        assert!(!EcuStatus::fit_together(&found));
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_bus_has_no_ecu() {
        let found = EcuStatus::scan(&mut SimulatedBus::new([])).await.unwrap();

        assert!(
            found
                .iter()
                .all(|(_, status)| *status == EcuStatus::NoAnswer)
        );
    }
}
