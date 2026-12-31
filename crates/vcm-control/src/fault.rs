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
    /// The monitor has found a fault and asks for the contactors to open.
    MonitorStopRequest,
    /// The inverter's status has been missing for 100 ms.
    InverterLost,
    /// The front BMS's fast status has been missing for 100 ms.
    FrontBmsLost,
    /// The rear BMS's fast status has been missing for 100 ms.
    RearBmsLost,
    /// The front BMS has not reported within 500 ms of wake, or is still
    /// blocked then.
    FrontBmsMissing,
    /// The rear BMS has not reported within 500 ms of wake, or is still blocked
    /// then.
    RearBmsMissing,
    /// A BMS has blocked itself during a close or while closed, such as after a
    /// reset.
    BmsBlocked,
    /// A BMS reports that safe power dropped during a close or while closed.
    SafePowerLost,
    /// A BMS does not see safe power 100 ms after the request.
    SafePowerMissing,
    /// Safe power is present before the monitor enabled it, or still
    /// present 100 ms after release.
    SafePowerStuck,
    /// A contactor has welded, by the pack voltages or its auxiliary
    /// contact.
    WeldedContactor,
    /// Precharge failed three times.
    PrechargeFailed,
    /// `V_out` of a closed pack is more than 5 V below `V_stack`, or more than
    /// 5 V from it when the pack has just closed.
    OutputBelowStack,
    /// A BMS does not know a pack voltage that a check needs.
    VoltageUnknown,
    /// The stack voltage of a pack does not agree with its cells before a
    /// close.
    StackVoltage,
    /// `V_link` and the BMS voltages have been more than 20 V apart for 1 s.
    MeasurementDisagreement,
    /// An auxiliary contact reads open while its contactor is closed.
    AuxiliaryContactOpen,
    /// The accelerator's signals or its supply have been outside their limits
    /// for 100 ms.
    Accelerator,
    /// The pedal's home switch is closed and ACCEL 1 is above the released
    /// limit. The lever has moved on the sensor shaft, the two signals are
    /// shorted together, or the wire of the switch is shorted to ground.
    PedalHomeClosed,
    /// The pedal's home switch is open and ACCEL 1 is at the rest position. The
    /// wire of the switch is broken.
    PedalHomeOpen,
    /// The two brake switches have disagreed for a second while the EV relay
    /// is on.
    BrakeSwitches,
    /// The gear lever's switches have given an impossible reading for 100 ms.
    GearLever,
    /// A BMS asks for the contactors to open.
    BmsOpenRequest,
    /// A BMS has tripped and opened its own outputs.
    BmsTrip,
}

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

impl ecu_core::Fault for Fault {
    type Reaction = Reaction;

    const ALL: &'static [Self] = &[
        Self::InterlockOpen,
        Self::MonitorLost,
        Self::MonitorStopRequest,
        Self::InverterLost,
        Self::FrontBmsLost,
        Self::RearBmsLost,
        Self::FrontBmsMissing,
        Self::RearBmsMissing,
        Self::BmsBlocked,
        Self::SafePowerLost,
        Self::SafePowerMissing,
        Self::SafePowerStuck,
        Self::WeldedContactor,
        Self::PrechargeFailed,
        Self::OutputBelowStack,
        Self::VoltageUnknown,
        Self::StackVoltage,
        Self::MeasurementDisagreement,
        Self::AuxiliaryContactOpen,
        Self::Accelerator,
        Self::PedalHomeClosed,
        Self::PedalHomeOpen,
        Self::BrakeSwitches,
        Self::GearLever,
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
            | Self::BmsBlocked
            | Self::SafePowerLost
            | Self::PrechargeFailed
            | Self::BmsTrip => Reaction::ImmediateOpen,
            Self::MonitorStopRequest
            | Self::InverterLost
            | Self::OutputBelowStack
            | Self::VoltageUnknown
            | Self::Accelerator
            | Self::BmsOpenRequest => Reaction::ControlledOpen,
            Self::FrontBmsMissing
            | Self::RearBmsMissing
            | Self::SafePowerMissing
            | Self::SafePowerStuck
            | Self::StackVoltage
            | Self::WeldedContactor => Reaction::NoClose,
            Self::MeasurementDisagreement
            | Self::AuxiliaryContactOpen
            | Self::PedalHomeClosed
            | Self::PedalHomeOpen => Reaction::Recorded,
            Self::BrakeSwitches | Self::GearLever => Reaction::RecordedOnly,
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
            (Fault::MonitorStopRequest, Reaction::ControlledOpen),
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
        ];

        assert_eq!(table.len(), Fault::ALL.len());
        for (fault, reaction) in table {
            assert_eq!(fault.reaction(), reaction, "{fault:?}");
        }
    }

    #[test]
    fn only_a_recorded_only_fault_allows_the_next_close() {
        for &fault in Fault::ALL {
            let allows = !fault.reaction().refuses_close();
            let recorded_only = matches!(fault, Fault::BrakeSwitches | Fault::GearLever);
            assert_eq!(allows, recorded_only, "{fault:?}");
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
