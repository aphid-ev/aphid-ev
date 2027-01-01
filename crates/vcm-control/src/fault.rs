//! The faults of the main application and the reaction to each: the code
//! form of the table under "Fault reactions" on the `safety` wiki page.
//!
//! Every fault latches until the next key cycle, when the VCM wakes with a
//! new application state.

pub use aphid_can::Fault;
use aphid_can::Severity;

/// What the main application does about a latched fault. Each reaction
/// includes the ones before it, so the most severe latched fault decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reaction {
    /// The fault is kept for the driver and the service tool, and changes
    /// nothing else. The next close is not refused.
    RecordedOnly,
    /// The contactors stay as they are and the car keeps driving, but the
    /// next close is refused.
    Recorded,
    /// A close in progress is abandoned and no close is started.
    NoClose,
    /// Zero torque and zero charge current, then every output open once the
    /// current is below 5 A, or after 1 s.
    ControlledOpen,
    /// Every output open in the next frame, whatever the current.
    ImmediateOpen,
}

impl Reaction {
    /// Whether the contactors stay open once they are open.
    pub fn refuses_close(self) -> bool {
        self >= Self::Recorded
    }

    /// Whether the car may no longer drive, with the contactors still closed or
    /// not.
    pub fn stops_driving(self) -> bool {
        self >= Self::NoClose
    }
}

/// The table on the `safety` wiki page.
impl From<Fault> for Reaction {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::InterlockOpen
            | Fault::SupervisorLost
            | Fault::FrontBmsLost
            | Fault::RearBmsLost
            | Fault::BmsBlocked
            | Fault::SafePowerLost
            | Fault::PrechargeFailed
            | Fault::BmsTrip
            // The supervisor cuts safe power by itself for these.
            | Fault::SupervisorInterlockOpen
            | Fault::SupervisorMainLost
            | Fault::SupervisorTorqueRequestLost
            | Fault::SupervisorStopIgnored => Self::ImmediateOpen,
            Fault::InverterLost
            | Fault::OutputBelowStack
            | Fault::VoltageUnknown
            | Fault::Accelerator
            | Fault::BmsOpenRequest
            // The supervisor asks for a stop for these.
            | Fault::SupervisorAcceleratorSignal
            | Fault::SupervisorAcceleratorSupply
            | Fault::SupervisorTorqueRequest
            | Fault::SupervisorDirectionChange => Self::ControlledOpen,
            Fault::FrontBmsMissing
            | Fault::RearBmsMissing
            | Fault::SafePowerMissing
            | Fault::SafePowerStuck
            | Fault::StackVoltage
            | Fault::WeldedContactor
            | Fault::ParametersNotLoaded => Self::NoClose,
            Fault::MeasurementDisagreement
            | Fault::AuxiliaryContactOpen
            | Fault::PedalHomeClosed
            | Fault::PedalHomeOpen => Self::Recorded,
            Fault::BrakeSwitches | Fault::GearLever => Self::RecordedOnly,
        }
    }
}

/// What the driver is told about it.
impl From<Reaction> for Severity {
    fn from(reaction: Reaction) -> Self {
        if reaction.stops_driving() {
            Self::Stop
        } else if reaction.refuses_close() {
            Self::NoRestart
        } else {
            Self::CheckLater
        }
    }
}

/// The faults latched since wake.
pub type Faults = ecu_core::FaultSet<Fault>;

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Fault as _;
    use vcm_common::link::SupervisorFault;

    /// One row for each row of the table on the `safety` wiki page that the
    /// VCM main detects or reacts to.
    #[test]
    fn the_reactions_follow_the_safety_page() {
        let table = [
            (Fault::InterlockOpen, Reaction::ImmediateOpen),
            (Fault::SupervisorLost, Reaction::ImmediateOpen),
            (Fault::InverterLost, Reaction::ControlledOpen),
            (Fault::FrontBmsLost, Reaction::ImmediateOpen),
            (Fault::RearBmsLost, Reaction::ImmediateOpen),
            (Fault::FrontBmsMissing, Reaction::NoClose),
            (Fault::RearBmsMissing, Reaction::NoClose),
            (Fault::BmsBlocked, Reaction::ImmediateOpen),
            (Fault::SafePowerLost, Reaction::ImmediateOpen),
            (Fault::SafePowerMissing, Reaction::NoClose),
            (Fault::SafePowerStuck, Reaction::NoClose),
            (Fault::WeldedContactor, Reaction::NoClose),
            (Fault::PrechargeFailed, Reaction::ImmediateOpen),
            (Fault::OutputBelowStack, Reaction::ControlledOpen),
            (Fault::VoltageUnknown, Reaction::ControlledOpen),
            (Fault::StackVoltage, Reaction::NoClose),
            (Fault::MeasurementDisagreement, Reaction::Recorded),
            (Fault::AuxiliaryContactOpen, Reaction::Recorded),
            (Fault::Accelerator, Reaction::ControlledOpen),
            (Fault::PedalHomeClosed, Reaction::Recorded),
            (Fault::PedalHomeOpen, Reaction::Recorded),
            (Fault::BrakeSwitches, Reaction::RecordedOnly),
            (Fault::GearLever, Reaction::RecordedOnly),
            (Fault::BmsOpenRequest, Reaction::ControlledOpen),
            (Fault::BmsTrip, Reaction::ImmediateOpen),
            (Fault::ParametersNotLoaded, Reaction::NoClose),
            (Fault::SupervisorInterlockOpen, Reaction::ImmediateOpen),
            (Fault::SupervisorMainLost, Reaction::ImmediateOpen),
            (Fault::SupervisorTorqueRequestLost, Reaction::ImmediateOpen),
            (Fault::SupervisorAcceleratorSignal, Reaction::ControlledOpen),
            (Fault::SupervisorAcceleratorSupply, Reaction::ControlledOpen),
            (Fault::SupervisorTorqueRequest, Reaction::ControlledOpen),
            (Fault::SupervisorDirectionChange, Reaction::ControlledOpen),
            (Fault::SupervisorStopIgnored, Reaction::ImmediateOpen),
        ];

        assert_eq!(table.len(), Fault::ALL.len());
        for (fault, reaction) in table {
            assert_eq!(Reaction::from(fault), reaction, "{fault:?}");
        }
    }

    /// Without load where the supervisor waits for it, and at once where it does not.
    #[test]
    fn the_reaction_to_the_supervisor_follows_what_the_supervisor_does() {
        for fault in [
            SupervisorFault::InterlockOpen,
            SupervisorFault::MainLost,
            SupervisorFault::TorqueRequestLost,
            SupervisorFault::AcceleratorSignal,
            SupervisorFault::AcceleratorSupply,
            SupervisorFault::TorqueRequest,
            SupervisorFault::DirectionChange,
            SupervisorFault::StopIgnored,
        ] {
            let expected = if fault.allows_stop() {
                Reaction::ControlledOpen
            } else {
                Reaction::ImmediateOpen
            };
            assert_eq!(Reaction::from(Fault::from(fault)), expected, "{fault:?}");
        }
    }

    #[test]
    fn only_a_recorded_only_fault_allows_the_next_close() {
        for &fault in Fault::ALL {
            let allows = !Reaction::from(fault).refuses_close();
            let recorded_only = matches!(fault, Fault::BrakeSwitches | Fault::GearLever);
            assert_eq!(allows, recorded_only, "{fault:?}");
        }
    }

    #[test]
    fn no_fault_has_no_reaction() {
        assert_eq!(Faults::new().reaction::<Reaction>(), None);
    }

    #[test]
    fn the_most_severe_fault_decides() {
        let faults = Faults::only(Fault::MeasurementDisagreement)
            .with(Fault::InverterLost)
            .with(Fault::WeldedContactor);

        assert_eq!(faults.reaction(), Some(Reaction::ControlledOpen));
        assert_eq!(
            faults.with(Fault::SupervisorLost).reaction(),
            Some(Reaction::ImmediateOpen)
        );
    }
}
