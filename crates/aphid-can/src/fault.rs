//! The faults of the VCM, and the message that tells the other nodes which of
//! them are latched.
//!
//! This is the one list of them. The display and the manager take the texts
//! from here. What the VCM does about each fault is in `vcm-control`.

use crate::bms::{BlockReason, Bms, OpenReason, ReasonText, TripReason};
use crate::field::{Bits, Entry, Format, Named, Reading};
use crate::{Content, Error};
use boot_protocol::NodeId;
use strum::{FromRepr, VariantArray};

/// A fault that the VCM latches until the next key cycle. Those that start with
/// `Supervisor` are found by its supervisor MCU, the others by its main MCU.
/// [`Fault::text`] describes each one.
///
/// The number is the code on Aphid-CAN. It keeps its meaning for good: the code of a
/// removed fault is not used again. 0 stands for no fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, VariantArray, FromRepr)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Fault {
    InterlockOpen = 1,
    SupervisorLost = 2,
    InverterLost = 3,
    FrontBmsLost = 4,
    RearBmsLost = 5,
    FrontBmsMissing = 6,
    RearBmsMissing = 7,
    BmsBlocked = 8,
    SafePowerLost = 9,
    SafePowerMissing = 10,
    SafePowerStuck = 11,
    WeldedContactor = 12,
    PrechargeFailed = 13,
    OutputBelowStack = 14,
    VoltageUnknown = 15,
    StackVoltage = 16,
    MeasurementDisagreement = 17,
    AuxiliaryContactOpen = 18,
    Accelerator = 19,
    PedalHomeClosed = 20,
    PedalHomeOpen = 21,
    BrakeSwitches = 22,
    GearLever = 23,
    BmsOpenRequest = 24,
    BmsTrip = 25,
    ParametersNotLoaded = 26,
    SupervisorInterlockOpen = 64,
    SupervisorMainLost = 65,
    SupervisorTorqueRequestLost = 66,
    SupervisorAcceleratorSignal = 67,
    SupervisorAcceleratorSupply = 68,
    SupervisorTorqueRequest = 69,
    SupervisorDirectionChange = 70,
    SupervisorStopIgnored = 71,
}

/// The derive makes the list, because the VCM does nothing about a fault that is
/// missing from it, and the compiler does not notice one.
impl ecu_core::Fault for Fault {
    const ALL: &'static [Self] = Self::VARIANTS;
}

/// What a person at the car or the bench needs to know about a fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaultText {
    /// Letters, digits and spaces, because the display has no other glyphs. At
    /// most [`FaultText::LONGEST_NAME`] characters.
    pub name: &'static str,
    /// What the VCM has seen, in whole sentences.
    pub description: &'static str,
    /// The most probable cause first. Empty when none is known.
    pub causes: &'static [&'static str],
}

impl FaultText {
    pub const LONGEST_NAME: usize = 28;
}

impl Fault {
    /// Whether the supervisor MCU finds the fault, and not the main MCU. The codes
    /// from 64 are its own.
    pub const fn is_from_supervisor(self) -> bool {
        self as u8 >= 64
    }

    /// `tools/wiki-tables` writes the table on the `faults` wiki page from this.
    pub const fn text(self) -> FaultText {
        match self {
            Self::InterlockOpen => FaultText {
                name: "Interlock open",
                description: "The main processor of the VCM reads the high voltage interlock loop as open.",
                causes: &[
                    "The emergency switch is pressed.",
                    "The service disconnect of the front pack is pulled.",
                    "A high voltage connector or enclosure is open.",
                    "A wire or the fuse of the loop is broken.",
                ],
            },
            Self::SupervisorLost => FaultText {
                name: "Supervisor lost",
                description: "The main processor of the VCM got no valid message from the supervisor for 100 ms, or none within 1 s after the VCM woke.",
                causes: &[
                    "The supervisor has reset or stopped.",
                    "The main processor has reset while the supply of the contactor coils was on. The supervisor ignores it until the next key cycle.",
                    "The supervisor has no working firmware.",
                ],
            },
            Self::InverterLost => FaultText {
                name: "Inverter lost",
                description: "The inverter stopped sending its status on EV-CAN for 100 ms.",
                causes: &[
                    "The inverter has lost its 12 V supply.",
                    "A wire of EV-CAN is broken or shorted.",
                ],
            },
            Self::FrontBmsLost => FaultText {
                name: "Front BMS lost",
                description: "The BMS of the front pack stopped sending on Aphid-CAN for 100 ms.",
                causes: &[
                    "The BMS has reset or lost its 12 V supply.",
                    "A wire of Aphid-CAN is broken or shorted.",
                ],
            },
            Self::RearBmsLost => FaultText {
                name: "Rear BMS lost",
                description: "The BMS of the rear pack stopped sending on Aphid-CAN for 100 ms.",
                causes: &[
                    "The BMS has reset or lost its 12 V supply.",
                    "A wire of Aphid-CAN is broken or shorted.",
                ],
            },
            Self::FrontBmsMissing => FaultText {
                name: "Front BMS missing",
                description: "The BMS of the front pack did not report within 500 ms after the VCM woke, or it was still blocked then.",
                causes: &[
                    "The BMS has no 12 V supply.",
                    "A wire of Aphid-CAN is broken or shorted.",
                    "The BMS has no valid measurements.",
                ],
            },
            Self::RearBmsMissing => FaultText {
                name: "Rear BMS missing",
                description: "The BMS of the rear pack did not report within 500 ms after the VCM woke, or it was still blocked then.",
                causes: &[
                    "The BMS has no 12 V supply.",
                    "A wire of Aphid-CAN is broken or shorted.",
                    "The BMS has no valid measurements.",
                ],
            },
            Self::BmsBlocked => FaultText {
                name: "BMS blocked",
                description: "A BMS stopped following the contactor commands while the contactors were closed or closing.",
                causes: &[
                    "The BMS has reset.",
                    "The contactor commands did not reach the BMS on Aphid-CAN.",
                    "The front pack was told to close without precharge.",
                ],
            },
            Self::SafePowerLost => FaultText {
                name: "Contactor supply lost",
                description: "A BMS lost the supply of the contactor coils while the contactors were closed or closing. The supervisor of the VCM switches that supply.",
                causes: &[
                    "The supervisor has cut the supply. It then reports a fault of its own.",
                    "The wire of the supply is broken or shorted.",
                ],
            },
            Self::SafePowerMissing => FaultText {
                name: "Contactor supply missing",
                description: "A BMS did not see the supply of the contactor coils within 100 ms after the VCM asked its supervisor for it.",
                causes: &[
                    "The accelerator pedal was pressed, or its home switch did not close.",
                    "The wire of the supply is broken or shorted.",
                ],
            },
            Self::SafePowerStuck => FaultText {
                name: "Contactor supply stuck on",
                description: "A BMS or the main processor of the VCM saw the supply of the contactor coils while it should be off.",
                causes: &[
                    "The switch of the supply in the VCM is damaged.",
                    "The wire of the supply is shorted to 12 V.",
                ],
            },
            Self::WeldedContactor => FaultText {
                name: "Welded contactor",
                description: "A contactor is closed while it should be open. There may be high voltage at the terminals of the packs.",
                causes: &[
                    "A contactor has welded, for example after an open under load.",
                    "The BMS cannot read the auxiliary contacts.",
                ],
            },
            Self::PrechargeFailed => FaultText {
                name: "Precharge failed",
                description: "The voltage of the inverter did not rise as it should in three attempts to precharge it.",
                causes: &[
                    "The high voltage bus is shorted or has a load on it.",
                    "The precharge contactor or its resistor is broken.",
                    "A high voltage cable or fuse is open.",
                ],
            },
            Self::OutputBelowStack => FaultText {
                name: "Pack output voltage wrong",
                description: "The voltage at the terminals of a closed pack was more than 5 V from the voltage of its cells.",
                causes: &[
                    "A contactor did not close.",
                    "A contactor or a connection has a high resistance.",
                ],
            },
            Self::VoltageUnknown => FaultText {
                name: "Pack voltage unknown",
                description: "A BMS did not know a voltage of its pack that the VCM needs for a check.",
                causes: &[
                    "The lead that measures the output of the pack is broken. The BMS remembers this until the service tool clears it.",
                    "The voltage measurement of the BMS has failed.",
                ],
            },
            Self::StackVoltage => FaultText {
                name: "Cell sum wrong",
                description: "The measured voltage of a pack did not agree with the sum of its cells before a close.",
                causes: &[
                    "A lead of the voltage measurement is broken.",
                    "The BMS measures a cell wrong.",
                ],
            },
            Self::MeasurementDisagreement => FaultText {
                name: "Voltages disagree",
                description: "The inverter and the two BMS measured voltages more than 20 V apart for 1 s while the contactors were closed.",
                causes: &["One of the three measures wrong."],
            },
            Self::AuxiliaryContactOpen => FaultText {
                name: "Auxiliary contact open",
                description: "The auxiliary contact of a closed contactor reads as open.",
                causes: &["The lead of the auxiliary contact is broken."],
            },
            Self::Accelerator => FaultText {
                name: "Accelerator fault",
                description: "The main processor of the VCM read a signal of the accelerator or its supply outside the limits for 100 ms.",
                causes: &[
                    "A wire or the connector of the accelerator sensor is broken or shorted.",
                    "The accelerator sensor is damaged.",
                ],
            },
            Self::PedalHomeClosed => FaultText {
                name: "Pedal switch closed",
                description: "The home switch of the accelerator pedal was closed for 1 s while the sensor said that the pedal was pressed.",
                causes: &[
                    "The lever has moved on the sensor shaft.",
                    "The two signals of the sensor are shorted together.",
                    "The wire of the switch is shorted to ground.",
                ],
            },
            Self::PedalHomeOpen => FaultText {
                name: "Pedal switch open",
                description: "The home switch of the accelerator pedal was open for 1 s while the sensor said that the pedal was released.",
                causes: &["The wire of the switch is broken."],
            },
            Self::BrakeSwitches => FaultText {
                name: "Brake switches disagree",
                description: "One brake switch was closed and the other open for 1 s.",
                causes: &[
                    "A brake switch is stuck or damaged.",
                    "The wire of a brake switch is broken.",
                ],
            },
            Self::GearLever => FaultText {
                name: "Gear lever fault",
                description: "The switches of the gear lever gave a reading that is not possible for 100 ms. The lever is ignored.",
                causes: &[
                    "A wire of the gear lever is broken.",
                    "A switch of the gear lever is damaged.",
                ],
            },
            Self::BmsOpenRequest => FaultText {
                name: "BMS asked to open",
                description: "A BMS asked the VCM to open the contactors to protect its cells.",
                causes: &[
                    "A voltage, a temperature or the current passed a limit, or a measurement was lost. The reason of the BMS says which.",
                ],
            },
            Self::BmsTrip => FaultText {
                name: "BMS tripped",
                description: "A BMS opened its contactors by itself to protect its cells.",
                causes: &[
                    "A short circuit on the high voltage bus.",
                    "The lead of the current shunt is broken.",
                    "The VCM did not open the contactors when the BMS asked for it.",
                ],
            },
            Self::ParametersNotLoaded => FaultText {
                name: "Parameters not loaded",
                description: "The VCM could not use all of its saved parameters, and runs on default values.",
                causes: &[
                    "New firmware does not accept a saved value.",
                    "The power was lost during the first save.",
                    "The FRAM of the VCM is damaged or does not answer.",
                ],
            },
            Self::SupervisorInterlockOpen => FaultText {
                name: "Supervisor interlock open",
                description: "The supervisor of the VCM read the high voltage interlock loop as open, and cut the supply of the contactors.",
                causes: &[
                    "The emergency switch is pressed.",
                    "The service disconnect of the front pack is pulled.",
                    "A high voltage connector or enclosure is open.",
                    "A wire or the fuse of the loop is broken.",
                ],
            },
            Self::SupervisorMainLost => FaultText {
                name: "VCM main processor lost",
                description: "The supervisor of the VCM got no valid message from the main processor for 100 ms, and cut the supply of the contactors.",
                causes: &["The main processor has reset or stopped."],
            },
            Self::SupervisorTorqueRequestLost => FaultText {
                name: "Torque request lost",
                description: "The supervisor of the VCM saw no new torque request on EV-CAN for 100 ms, and cut the supply of the contactors.",
                causes: &[
                    "A wire of EV-CAN is broken or shorted.",
                    "The main processor of the VCM has an error in its software.",
                ],
            },
            Self::SupervisorAcceleratorSignal => FaultText {
                name: "Accelerator signal fault",
                description: "The supervisor of the VCM read a signal of the accelerator outside its limits, or two signals that do not agree, for 100 ms.",
                causes: &[
                    "A wire or the connector of the accelerator sensor is broken or shorted.",
                    "The accelerator sensor is damaged.",
                ],
            },
            Self::SupervisorAcceleratorSupply => FaultText {
                name: "Accelerator supply fault",
                description: "The supervisor of the VCM read the supply of the accelerator sensor outside 4.5 V to 5.5 V for 100 ms.",
                causes: &["The supply is shorted to ground or to 12 V."],
            },
            Self::SupervisorTorqueRequest => FaultText {
                name: "Torque request too high",
                description: "The main processor of the VCM asked for more torque than its supervisor allows for the pedals.",
                causes: &[
                    "The two processors read a brake switch or the pedal differently, because of a bad connection.",
                    "The main processor of the VCM has an error in its software.",
                ],
            },
            Self::SupervisorDirectionChange => FaultText {
                name: "Direction changed in motion",
                description: "The main processor of the VCM changed the direction while the supervisor saw the car move.",
                causes: &["The main processor of the VCM has an error in its software."],
            },
            Self::SupervisorStopIgnored => FaultText {
                name: "Stop ignored",
                description: "The main processor of the VCM did not stop the car when its supervisor asked for it, and the supervisor cut the supply of the contactors.",
                causes: &["The main processor of the VCM has an error in its software."],
            },
        }
    }
}

/// The code of a fault, which may come from a newer VCM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FaultCode {
    Known(Fault),
    /// A fault that this version does not know.
    Unknown(u8),
}

impl FaultCode {
    pub const fn get(self) -> u8 {
        match self {
            Self::Known(fault) => fault as u8,
            Self::Unknown(code) => code,
        }
    }
}

impl From<u8> for FaultCode {
    fn from(code: u8) -> Self {
        Fault::from_repr(code).map_or(Self::Unknown(code), Self::Known)
    }
}

/// What a fault means for the driver. A more serious one compares greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Severity {
    /// The car drives and starts as usual. It needs a repair.
    CheckLater = 1,
    /// The car keeps driving. Once it is switched off, it does not start
    /// again.
    NoRestart = 2,
    /// The car stops, or does not start.
    Stop = 3,
}

impl Named for Severity {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::CheckLater => "Check later",
            Self::NoRestart => "No restart",
            Self::Stop => "Stop",
        }
    }
}

impl TryFrom<u8> for Severity {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

/// What a BMS gave as the reason for a fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BmsReason {
    Block(BlockReason),
    OpenRequest(OpenReason),
    Trip(TripReason),
}

impl BmsReason {
    pub const fn text(self) -> ReasonText {
        match self {
            Self::Block(reason) => reason.text(),
            Self::OpenRequest(reason) => reason.text(),
            Self::Trip(reason) => reason.text(),
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Block(reason) => reason as u8,
            Self::OpenRequest(reason) => reason as u8,
            Self::Trip(reason) => reason as u8,
        }
    }

    /// The node ID of the BMS in bits 7 to 4 and its reason in bits 3 to 0, or 0
    /// for none.
    pub(crate) fn encode(bms: Option<(Bms, Self)>) -> u8 {
        bms.map_or(0, |(bms, reason)| bms.node().get() << 4 | reason.code())
    }

    /// What [`BmsReason::encode`] made for the fault `code`.
    pub(crate) fn decode(code: FaultCode, byte: u8) -> Option<(Bms, Self)> {
        NodeId::new(byte >> 4)
            .and_then(|node| Bms::try_from(node).ok())
            .zip(Self::from_code(code, byte & 0x0f))
    }

    /// `None` for a fault that has no reason from a BMS.
    fn from_code(fault: FaultCode, code: u8) -> Option<Self> {
        match fault {
            FaultCode::Known(Fault::BmsBlocked) => Some(Self::Block(BlockReason::from_code(code))),
            FaultCode::Known(Fault::BmsOpenRequest) => {
                OpenReason::from_code(code).map(Self::OpenRequest)
            }
            FaultCode::Known(Fault::BmsTrip) => Some(Self::Trip(TripReason::from_code(code))),
            _ => None,
        }
    }
}

/// One latched fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FaultReport {
    pub code: FaultCode,
    pub severity: Severity,
    /// For [`Fault::BmsBlocked`], [`Fault::BmsOpenRequest`] and
    /// [`Fault::BmsTrip`]. When both BMS have a reason, each has a report.
    pub bms: Option<(Bms, BmsReason)>,
    /// Which of the reports this is, from 1 to `count`.
    pub position: u8,
    pub count: u8,
}

/// The faults that the VCM has latched. Each message has one of them, and the
/// VCM goes through them in turn.
///
/// The number of reports only grows until the next key cycle. When it changes,
/// the VCM starts again from the first, and so does a receiver that collects
/// them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FaultStatus {
    #[default]
    NoFault,
    Latched(FaultReport),
}

impl FaultStatus {
    /// `None` when no fault is latched.
    pub const fn report(&self) -> Option<&FaultReport> {
        match self {
            Self::NoFault => None,
            Self::Latched(report) => Some(report),
        }
    }

    /// A field of the report, or none when there is no report.
    fn of_report(&self, reading: fn(&FaultReport) -> Reading) -> Reading {
        self.report().map_or(Reading::NONE, reading)
    }
}

impl Content for FaultStatus {
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Fault",
            description: "A fault that the VCM has latched. One from newer firmware only has its code.",
            bits: Bits::bytes(0, 1),
            format: Format::Text("The code of the fault, 0 for none"),
            reading: |status| {
                status.of_report(|report| match report.code {
                    FaultCode::Known(fault) => Reading::Text(fault.text().name),
                    FaultCode::Unknown(code) => Reading::number(code, 0, ""),
                })
            },
        },
        Entry {
            name: "Severity",
            description: "Whether the car stops, does not start again, or only needs a check.",
            bits: Bits::bytes(1, 1),
            format: Format::codes::<Severity>(),
            reading: |status| status.of_report(|report| report.severity.into()),
        },
        Entry {
            name: "BMS",
            description: "The pack that the fault is about, when a BMS gave the reason.",
            bits: Bits::within(2, 7, 4),
            format: Format::Text("The node ID of the BMS, 0 for none"),
            reading: |status| {
                status.of_report(|report| report.bms.map_or(Reading::NONE, |(bms, _)| bms.into()))
            },
        },
        Entry {
            name: "BMS reason",
            description: "Why the BMS opened its contactors or asked for it.",
            bits: Bits::within(2, 3, 0),
            format: Format::Text("The code of the block, open or trip reason"),
            reading: |status| {
                status.of_report(|report| {
                    report
                        .bms
                        .map_or(Reading::NONE, |(_, reason)| reason.text().into())
                })
            },
        },
        Entry {
            name: "Report",
            description: "Which of the latched faults this is, from 1. The VCM sends them in turn.",
            bits: Bits::bytes(3, 1),
            format: Format::number("1", &[]),
            reading: |status| status.of_report(|report| Reading::number(report.position, 0, "")),
        },
        Entry {
            name: "Reports",
            description: "How many faults are latched.",
            bits: Bits::bytes(4, 1),
            format: Format::number("1", &[]),
            reading: |status| status.of_report(|report| Reading::number(report.count, 0, "")),
        },
    ];

    fn to_bytes(self) -> [u8; 6] {
        let Self::Latched(report) = self else {
            return [0; 6];
        };
        [
            report.code.get(),
            report.severity as u8,
            BmsReason::encode(report.bms),
            report.position,
            report.count,
            0,
        ]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [code, severity, bms, position, count, _] = data;
        if code == 0 {
            return Ok(Self::NoFault);
        }
        if position == 0 || position > count {
            return Err(Error::BadValue);
        }
        let code = FaultCode::from(code);

        Ok(Self::Latched(FaultReport {
            code,
            severity: Severity::try_from(severity)?,
            bms: BmsReason::decode(code, bms),
            position,
            count,
        }))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::tests::sealed;
    use crate::{AliveCounter, FAULT_STATUS_ID, Message};
    use ecu_core::Fault as _;

    /// The codes are written out here, so that a change of one fails. A new
    /// fault is added to this table, and no line of it ever changes.
    const CODES: [(u8, Fault); 34] = [
        (1, Fault::InterlockOpen),
        (2, Fault::SupervisorLost),
        (3, Fault::InverterLost),
        (4, Fault::FrontBmsLost),
        (5, Fault::RearBmsLost),
        (6, Fault::FrontBmsMissing),
        (7, Fault::RearBmsMissing),
        (8, Fault::BmsBlocked),
        (9, Fault::SafePowerLost),
        (10, Fault::SafePowerMissing),
        (11, Fault::SafePowerStuck),
        (12, Fault::WeldedContactor),
        (13, Fault::PrechargeFailed),
        (14, Fault::OutputBelowStack),
        (15, Fault::VoltageUnknown),
        (16, Fault::StackVoltage),
        (17, Fault::MeasurementDisagreement),
        (18, Fault::AuxiliaryContactOpen),
        (19, Fault::Accelerator),
        (20, Fault::PedalHomeClosed),
        (21, Fault::PedalHomeOpen),
        (22, Fault::BrakeSwitches),
        (23, Fault::GearLever),
        (24, Fault::BmsOpenRequest),
        (25, Fault::BmsTrip),
        (26, Fault::ParametersNotLoaded),
        (64, Fault::SupervisorInterlockOpen),
        (65, Fault::SupervisorMainLost),
        (66, Fault::SupervisorTorqueRequestLost),
        (67, Fault::SupervisorAcceleratorSignal),
        (68, Fault::SupervisorAcceleratorSupply),
        (69, Fault::SupervisorTorqueRequest),
        (70, Fault::SupervisorDirectionChange),
        (71, Fault::SupervisorStopIgnored),
    ];

    #[test]
    fn a_code_keeps_its_fault() {
        assert!(CODES.iter().map(|(_, fault)| fault).eq(Fault::ALL));
        for (code, fault) in CODES {
            assert_eq!(FaultCode::Known(fault).get(), code);
            assert_eq!(FaultCode::from(code), FaultCode::Known(fault));
        }
        for code in 0..=u8::MAX {
            let known = CODES.iter().any(|&(known, _)| known == code);
            assert_eq!(FaultCode::from(code) == FaultCode::Unknown(code), !known);
            assert_eq!(FaultCode::from(code).get(), code);
        }
    }

    #[test]
    fn every_fault_has_texts_that_the_display_can_show() {
        for &fault in Fault::ALL {
            let FaultText {
                name,
                description,
                causes,
            } = fault.text();
            assert!(
                (1..=FaultText::LONGEST_NAME).contains(&name.len()),
                "{fault:?}"
            );
            assert!(
                name.chars().all(|c| c.is_ascii_alphanumeric() || c == ' '),
                "{fault:?}"
            );
            for sentence in causes.iter().chain([&description]) {
                assert!(sentence.ends_with('.'), "{fault:?}: {sentence}");
                assert!(sentence.is_ascii(), "{fault:?}: {sentence}");
            }
        }
    }

    #[test]
    fn no_two_faults_have_the_same_name() {
        for (index, fault) in Fault::ALL.iter().enumerate() {
            for other in &Fault::ALL[..index] {
                assert_ne!(fault.text().name, other.text().name);
            }
        }
    }

    const TRIP: FaultReport = FaultReport {
        code: FaultCode::Known(Fault::BmsTrip),
        severity: Severity::Stop,
        bms: Some((Bms::Rear, BmsReason::Trip(TripReason::CurrentHigh))),
        position: 2,
        count: 3,
    };

    /// The CRC bytes here come from a separate implementation in Python.
    #[test]
    fn a_fault_status_has_these_bytes() {
        let message = Message::FaultStatus(FaultStatus::Latched(TRIP));
        assert_eq!(message.id(), 0x620);
        assert_eq!(
            message.encode(AliveCounter::new(6)),
            [0x19, 0x03, 0x24, 0x02, 0x03, 0x00, 0x06, 0x01]
        );

        assert_eq!(
            Message::FaultStatus(FaultStatus::NoFault).encode(AliveCounter::new(9)),
            [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x04]
        );
    }

    fn round_trip(status: FaultStatus) {
        let message = Message::FaultStatus(status);
        let counter = AliveCounter::new(4);
        assert_eq!(
            Message::decode(message.id(), &message.encode(counter)),
            Ok((message, counter))
        );
    }

    #[test]
    fn a_fault_status_round_trips() {
        round_trip(FaultStatus::NoFault);
        for &fault in Fault::ALL {
            for severity in [Severity::CheckLater, Severity::NoRestart, Severity::Stop] {
                round_trip(FaultStatus::Latched(FaultReport {
                    code: FaultCode::Known(fault),
                    severity,
                    bms: None,
                    position: 1,
                    count: 1,
                }));
            }
        }
    }

    #[test]
    fn the_reason_of_each_bms_round_trips() {
        let blocks = [
            BlockReason::CommandLost,
            BlockReason::SafePowerLost,
            BlockReason::Started,
            BlockReason::NotPrecharged,
            BlockReason::Other,
        ]
        .map(|reason| (Fault::BmsBlocked, BmsReason::Block(reason)));
        let requests = [
            OpenReason::CellVoltageHigh,
            OpenReason::CellVoltageLow,
            OpenReason::TemperatureHigh,
            OpenReason::TemperatureLow,
            OpenReason::CurrentHigh,
            OpenReason::MeasurementLost,
            OpenReason::Other,
        ]
        .map(|reason| (Fault::BmsOpenRequest, BmsReason::OpenRequest(reason)));
        let trips = [
            TripReason::CurrentHigh,
            TripReason::OpenRequestIgnored,
            TripReason::Other,
        ]
        .map(|reason| (Fault::BmsTrip, BmsReason::Trip(reason)));

        for (fault, reason) in blocks.into_iter().chain(requests).chain(trips) {
            for bms in [Bms::Front, Bms::Rear] {
                round_trip(FaultStatus::Latched(FaultReport {
                    code: FaultCode::Known(fault),
                    bms: Some((bms, reason)),
                    ..TRIP
                }));
            }
        }
    }

    fn decode(content: [u8; 7]) -> Result<FaultStatus, Error> {
        match Message::decode(FAULT_STATUS_ID, &sealed(FAULT_STATUS_ID, content))? {
            (Message::FaultStatus(status), _) => Ok(status),
            other => panic!("{other:?}"),
        }
    }

    /// A newer VCM may have more faults, and a detail that only it knows.
    #[test]
    fn a_fault_that_is_not_known_keeps_its_severity() {
        assert_eq!(
            decode([200, 2, 0x35, 1, 1, 0xff, 0xf0]),
            Ok(FaultStatus::Latched(FaultReport {
                code: FaultCode::Unknown(200),
                severity: Severity::NoRestart,
                bms: None,
                position: 1,
                count: 1,
            }))
        );
    }

    #[test]
    fn values_that_make_no_sense_are_rejected() {
        for content in [
            [1, 0, 0, 1, 1, 0, 0],
            [1, 4, 0, 1, 1, 0, 0],
            [1, 3, 0, 0, 1, 0, 0],
            [1, 3, 0, 2, 1, 0, 0],
        ] {
            assert_eq!(decode(content), Err(Error::BadValue), "{content:?}");
        }
    }

    #[test]
    fn the_severities_have_these_codes() {
        for (code, severity) in [
            (1, Severity::CheckLater),
            (2, Severity::NoRestart),
            (3, Severity::Stop),
        ] {
            assert_eq!(severity as u8, code);
        }
    }
}
