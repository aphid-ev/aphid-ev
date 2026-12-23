//! The faults of the main application and the reaction to each: the code
//! form of the table under "Fault reactions" on the `safety` wiki page.
//!
//! Every fault latches until the next key cycle, when the VCM wakes with a
//! new application state.

/// A fault the main application detects, or reacts to when a BMS reports
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The HV interlock loop is open.
    InterlockOpen,
    /// The monitor has been silent on the serial link for 100 ms.
    MonitorLost,
    /// The inverter's status has been missing for 100 ms.
    InverterLost,
    /// The front BMS's fast status has been missing for 100 ms.
    FrontBmsLost,
    /// The rear BMS's fast status has been missing for 100 ms.
    RearBmsLost,
    /// The front BMS has not reported within 500 ms of wake.
    FrontBmsMissing,
    /// The rear BMS has not reported within 500 ms of wake.
    RearBmsMissing,
    /// A BMS reports that safe power dropped while its outputs were on.
    SafePowerLost,
    /// Safe power is present before the monitor enabled it, or still
    /// present 100 ms after release.
    SafePowerStuck,
    /// A contactor has welded, by the pack voltages or its auxiliary
    /// contact.
    WeldedContactor,
    /// Precharge failed three times.
    PrechargeFailed,
    /// `V_out` is more than 5 V below `V_stack` while closed.
    OutputBelowStack,
    /// `V_link` and the BMS voltages have been more than 20 V apart for 1 s.
    MeasurementDisagreement,
    /// An auxiliary contact reads open while its contactor is closed.
    AuxiliaryContactOpen,
    /// A BMS asks for the contactors to open.
    BmsOpenRequest,
    /// A BMS has tripped and opened its own outputs.
    BmsTrip,
}

/// What the main application does about a latched fault. Each reaction
/// includes the ones before it, so the most severe latched fault decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reaction {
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

impl ecu_core::Fault for Fault {
    type Reaction = Reaction;

    const ALL: &'static [Self] = &[
        Self::InterlockOpen,
        Self::MonitorLost,
        Self::InverterLost,
        Self::FrontBmsLost,
        Self::RearBmsLost,
        Self::FrontBmsMissing,
        Self::RearBmsMissing,
        Self::SafePowerLost,
        Self::SafePowerStuck,
        Self::WeldedContactor,
        Self::PrechargeFailed,
        Self::OutputBelowStack,
        Self::MeasurementDisagreement,
        Self::AuxiliaryContactOpen,
        Self::BmsOpenRequest,
        Self::BmsTrip,
    ];

    /// The reaction to this fault, from the table on the `safety` wiki page.
    fn reaction(self) -> Reaction {
        match self {
            Self::InterlockOpen
            | Self::MonitorLost
            | Self::FrontBmsLost
            | Self::RearBmsLost
            | Self::SafePowerLost
            | Self::PrechargeFailed
            | Self::BmsTrip => Reaction::ImmediateOpen,
            Self::InverterLost | Self::OutputBelowStack | Self::BmsOpenRequest => {
                Reaction::ControlledOpen
            }
            Self::FrontBmsMissing
            | Self::RearBmsMissing
            | Self::SafePowerStuck
            | Self::WeldedContactor => Reaction::NoClose,
            Self::MeasurementDisagreement | Self::AuxiliaryContactOpen => Reaction::Recorded,
        }
    }
}

/// The faults latched since wake.
pub type Faults = ecu_core::FaultSet<Fault>;

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Fault as _;

    /// One row for each row of the table on the `safety` wiki page that the
    /// VCM main detects or reacts to.
    #[test]
    fn the_reactions_follow_the_safety_page() {
        let table = [
            (Fault::InterlockOpen, Reaction::ImmediateOpen),
            (Fault::MonitorLost, Reaction::ImmediateOpen),
            (Fault::InverterLost, Reaction::ControlledOpen),
            (Fault::FrontBmsLost, Reaction::ImmediateOpen),
            (Fault::RearBmsLost, Reaction::ImmediateOpen),
            (Fault::FrontBmsMissing, Reaction::NoClose),
            (Fault::RearBmsMissing, Reaction::NoClose),
            (Fault::SafePowerLost, Reaction::ImmediateOpen),
            (Fault::SafePowerStuck, Reaction::NoClose),
            (Fault::WeldedContactor, Reaction::NoClose),
            (Fault::PrechargeFailed, Reaction::ImmediateOpen),
            (Fault::OutputBelowStack, Reaction::ControlledOpen),
            (Fault::MeasurementDisagreement, Reaction::Recorded),
            (Fault::AuxiliaryContactOpen, Reaction::Recorded),
            (Fault::BmsOpenRequest, Reaction::ControlledOpen),
            (Fault::BmsTrip, Reaction::ImmediateOpen),
        ];

        assert_eq!(table.len(), Fault::ALL.len());
        for (fault, reaction) in table {
            assert_eq!(fault.reaction(), reaction, "{fault:?}");
        }
    }

    #[test]
    fn no_fault_has_no_reaction() {
        assert_eq!(Faults::new().reaction(), None);
    }

    #[test]
    fn the_most_severe_fault_decides() {
        let faults = Faults::only(Fault::MeasurementDisagreement)
            .with(Fault::InverterLost)
            .with(Fault::WeldedContactor);

        assert_eq!(faults.reaction(), Some(Reaction::ControlledOpen));
        assert_eq!(
            faults.with(Fault::MonitorLost).reaction(),
            Some(Reaction::ImmediateOpen)
        );
    }
}
