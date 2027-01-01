//! The messages between the VCM and the BMS controllers.
//!
//! Safety-relevant: these carry the contactor commands, the current limits
//! and the trips. The `contactors` wiki page says what each side does with
//! them.

use crate::quantity::{
    CellVoltage, Celsius, CurrentLimit, PackVoltage, StateOfCharge, StringCurrent,
};
use crate::{Content, Error};
use boot_protocol::NodeId;
use strum::FromRepr;

/// One of the two BMS controllers, which is also one of the two packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Bms {
    Front,
    Rear,
}

impl Bms {
    pub const fn node(self) -> NodeId {
        match self {
            Self::Front => NodeId::FRONT_BMS,
            Self::Rear => NodeId::REAR_BMS,
        }
    }
}

impl TryFrom<NodeId> for Bms {
    type Error = Error;

    fn try_from(node: NodeId) -> Result<Self, Error> {
        match node {
            NodeId::FRONT_BMS => Ok(Self::Front),
            NodeId::REAR_BMS => Ok(Self::Rear),
            _ => Err(Error::UnknownFrame),
        }
    }
}

/// The contactor outputs of one BMS, true for closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Contactors {
    pub negative: bool,
    pub positive: bool,
    /// Only the front pack has a precharge contactor.
    pub precharge: bool,
}

impl Contactors {
    /// Every contactor open.
    pub const OPEN: Self = Self {
        negative: false,
        positive: false,
        precharge: false,
    };

    pub fn is_open(&self) -> bool {
        *self == Self::OPEN
    }

    /// Whether both main contactors are closed, which connects the pack to
    /// its terminals.
    pub const fn is_closed(&self) -> bool {
        self.negative && self.positive
    }
}

/// The contactors of the rear pack, true for closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RearContactors {
    pub negative: bool,
    pub positive: bool,
}

impl From<RearContactors> for Contactors {
    fn from(rear: RearContactors) -> Self {
        Self {
            negative: rear.negative,
            positive: rear.positive,
            precharge: false,
        }
    }
}

/// What the VCM wants every contactor to do. One frame commands both packs,
/// so they act on the same command. `Default` has every contactor open.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 | Bit 7 front negative, 6 front positive, 5 precharge, 4 rear negative, 3 rear positive, 2 fault clear |
/// | 1 to 2 | Cell voltage to balance to, 1 mV per bit, 0 for no balancing |
/// | 3 to 5 | Reserved |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ContactorCommand {
    pub front: Contactors,
    pub rear: RearContactors,
    /// Clears a trip whose cause has gone, in a BMS with every output
    /// commanded open.
    pub fault_clear: bool,
    /// The BMS controllers discharge the cells above this voltage. `None`
    /// for no balancing, and a target of 0 mV is sent as `None`. A VCM from
    /// before this field sends zeros here.
    pub balance_to: Option<CellVoltage>,
}

impl ContactorCommand {
    /// The part of the command for one pack.
    pub fn contactors(&self, bms: Bms) -> Contactors {
        match bms {
            Bms::Front => self.front,
            Bms::Rear => self.rear.into(),
        }
    }

    /// Whether every contactor of both packs is commanded open.
    pub fn is_open(&self) -> bool {
        self.front.is_open() && Contactors::from(self.rear).is_open()
    }
}

impl Content for ContactorCommand {
    fn to_bytes(self) -> [u8; 6] {
        let bits = u8::from(self.front.negative) << 7
            | u8::from(self.front.positive) << 6
            | u8::from(self.front.precharge) << 5
            | u8::from(self.rear.negative) << 4
            | u8::from(self.rear.positive) << 3
            | u8::from(self.fault_clear) << 2;

        let [high, low] = self
            .balance_to
            .map_or(0, CellVoltage::as_millivolts)
            .to_be_bytes();

        [bits, high, low, 0, 0, 0]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [bits, high, low, ..] = data;
        let bit = |n: u8| bits & 1 << n != 0;

        Ok(Self {
            front: Contactors {
                negative: bit(7),
                positive: bit(6),
                precharge: bit(5),
            },
            rear: RearContactors {
                negative: bit(4),
                positive: bit(3),
            },
            fault_clear: bit(2),
            balance_to: match u16::from_be_bytes([high, low]) {
                0 => None,
                millivolts => CellVoltage::from_millivolts(millivolts),
            },
        })
    }
}

/// Why a BMS asks the VCM for a controlled open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum OpenReason {
    CellVoltageHigh = 1,
    CellVoltageLow = 2,
    TemperatureHigh = 3,
    TemperatureLow = 4,
    CurrentHigh = 5,
    /// The isoSPI chain or the shunt.
    MeasurementLost = 6,
    /// A reason that this version does not know.
    Other = 15,
}

impl OpenReason {
    /// `None` for 0, no request. A newer BMS may have reasons that this
    /// version lacks. They still count as a request.
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        (code != 0).then(|| Self::from_repr(code).unwrap_or(Self::Other))
    }
}

/// Why a BMS ignores close commands. The `contactors` wiki page says what
/// releases it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum BlockReason {
    CommandLost = 1,
    SafePowerLost = 2,
    /// The BMS has started, after a wake or a reset, and has not been
    /// released since. A BMS that resets while the car drives can then not
    /// close its contactors without precharge.
    Started = 3,
    /// The front BMS was commanded to close its pack while the voltages on
    /// the two sides of its contactors were apart or not known.
    NotPrecharged = 4,
    /// A reason that this version does not know.
    Other = 15,
}

impl BlockReason {
    pub(crate) fn from_code(code: u8) -> Self {
        Self::from_repr(code).unwrap_or(Self::Other)
    }
}

/// Why a BMS opened its outputs to protect its cells. The other limits of the
/// cells only make an [`OpenReason`], so that the VCM can reduce the current
/// first. The codes 1 to 3 are not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum TripReason {
    /// A short circuit, or a broken lead of the shunt.
    CurrentHigh = 4,
    /// The VCM still commanded an output closed 1.5 s after the open request.
    OpenRequestIgnored = 5,
    /// A reason that this version does not know.
    Other = 15,
}

impl TripReason {
    pub(crate) fn from_code(code: u8) -> Self {
        Self::from_repr(code).unwrap_or(Self::Other)
    }
}

/// What a BMS does with the contactor commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BmsState {
    /// It drives its outputs as commanded.
    Following,
    /// It holds its outputs open until it is released.
    Blocked(BlockReason),
    /// It holds its outputs open until the VCM clears the trip.
    Tripped(TripReason),
}

/// A BMS that has just started, so that a status that nobody has filled in
/// never says that the BMS follows commands.
impl Default for BmsState {
    fn default() -> Self {
        Self::Blocked(BlockReason::Started)
    }
}

impl BmsState {
    /// The state and its reason, as their fields.
    const fn codes(self) -> (u8, u8) {
        match self {
            Self::Following => (0, 0),
            Self::Blocked(reason) => (1, reason as u8),
            Self::Tripped(reason) => (2, reason as u8),
        }
    }

    fn from_codes(state: u8, reason: u8) -> Result<Self, Error> {
        Ok(match state {
            0 => Self::Following,
            1 => Self::Blocked(BlockReason::from_code(reason)),
            2 => Self::Tripped(TripReason::from_code(reason)),
            _ => return Err(Error::BadValue),
        })
    }
}

/// The state of a BMS and what its pack allows. `Default` is blocked and
/// allows no current.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 | [`BmsState`] in bits 7 to 6, bit 5 negative, 4 positive, 3 precharge, 2 safe power, 1 stack voltage fault, 0 contact mismatch |
/// | 1 | [`OpenReason`] in bits 7 to 4, [`BlockReason`] or [`TripReason`] in bits 3 to 0, 0 for none |
/// | 2 to 4 | Discharge limit in the high 12 bits, charge limit in the low 12, 0.1 A per bit |
/// | 5 | State of charge, 0.5 % per bit, `0xff` while it is not known |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BmsStatus {
    pub state: BmsState,
    /// The outputs as the BMS drives them, not as commanded.
    pub contactors: Contactors,
    /// The BMS sees the contactor coil supply from the VCM.
    pub safe_power: bool,
    /// The stack voltage does not agree with the sum of the cells.
    pub stack_voltage_fault: bool,
    /// The auxiliary contact of a main contactor does not agree with its
    /// output, or has not been read yet. With every output open, a main
    /// contactor has welded.
    pub contact_mismatch: bool,
    pub open_request: Option<OpenReason>,
    pub discharge_limit: CurrentLimit,
    pub charge_limit: CurrentLimit,
    pub state_of_charge: Option<StateOfCharge>,
}

impl Content for BmsStatus {
    fn to_bytes(self) -> [u8; 6] {
        let (state, reason) = self.state.codes();
        let [a, b, c] = CurrentLimit::encode_pair(self.discharge_limit, self.charge_limit);

        [
            state << 6
                | u8::from(self.contactors.negative) << 5
                | u8::from(self.contactors.positive) << 4
                | u8::from(self.contactors.precharge) << 3
                | u8::from(self.safe_power) << 2
                | u8::from(self.stack_voltage_fault) << 1
                | u8::from(self.contact_mismatch),
            self.open_request.map_or(0, |reason| reason as u8) << 4 | reason,
            a,
            b,
            c,
            StateOfCharge::encode(self.state_of_charge),
        ]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [bits, reasons, a, b, c, charge] = data;
        let bit = |n: u8| bits & 1 << n != 0;
        let (discharge_limit, charge_limit) = CurrentLimit::decode_pair([a, b, c]);

        Ok(Self {
            state: BmsState::from_codes(bits >> 6, reasons & 0x0f)?,
            contactors: Contactors {
                negative: bit(5),
                positive: bit(4),
                precharge: bit(3),
            },
            safe_power: bit(2),
            stack_voltage_fault: bit(1),
            contact_mismatch: bit(0),
            open_request: OpenReason::from_code(reasons >> 4),
            discharge_limit,
            charge_limit,
            state_of_charge: StateOfCharge::decode(charge)?,
        })
    }
}

/// The voltages of a pack and the current of the string. `None` is a value
/// the BMS does not have, so that it never passes for 0 V or 0 A.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | Stack voltage, 10 mV per bit, `0xffff` while it is not known |
/// | 2 to 3 | Output voltage, the same way |
/// | 4 to 5 | String current, signed, 0.1 A per bit, `0x8000` while it is not known |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BmsMeasurements {
    /// Across the cell stack, inside the contactors.
    pub stack: Option<PackVoltage>,
    /// Across the terminals of the pack, outside the contactors.
    pub output: Option<PackVoltage>,
    /// From the shunt in the pack. The packs are in series, so the two
    /// controllers measure the same current, each with its own error.
    pub current: Option<StringCurrent>,
}

impl Content for BmsMeasurements {
    fn to_bytes(self) -> [u8; 6] {
        let [a, b] = PackVoltage::encode(self.stack);
        let [c, d] = PackVoltage::encode(self.output);
        let [e, f] = StringCurrent::encode(self.current);

        [a, b, c, d, e, f]
    }

    fn from_bytes([a, b, c, d, e, f]: [u8; 6]) -> Result<Self, Error> {
        Ok(Self {
            stack: PackVoltage::decode([a, b]),
            output: PackVoltage::decode([c, d]),
            current: StringCurrent::decode([e, f]),
        })
    }
}

/// The lowest and highest cell of a pack. The VCM balances both packs to the
/// lowest cell and ends a charge on the highest one.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | Lowest cell voltage, 1 mV per bit, `0xffff` while it is not known |
/// | 2 to 3 | Highest cell voltage, the same way |
/// | 4 | Lowest temperature, signed, 1 °C per bit, `0x80` while it is not known |
/// | 5 | Highest temperature, the same way |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CellExtremes {
    pub min_voltage: Option<CellVoltage>,
    pub max_voltage: Option<CellVoltage>,
    pub min_temperature: Option<Celsius>,
    pub max_temperature: Option<Celsius>,
}

impl Content for CellExtremes {
    fn to_bytes(self) -> [u8; 6] {
        let [a, b] = CellVoltage::encode(self.min_voltage);
        let [c, d] = CellVoltage::encode(self.max_voltage);

        [
            a,
            b,
            c,
            d,
            Celsius::encode(self.min_temperature),
            Celsius::encode(self.max_temperature),
        ]
    }

    fn from_bytes([a, b, c, d, e, f]: [u8; 6]) -> Result<Self, Error> {
        Ok(Self {
            min_voltage: CellVoltage::decode([a, b]),
            max_voltage: CellVoltage::decode([c, d]),
            min_temperature: Celsius::decode(e),
            max_temperature: Celsius::decode(f),
        })
    }
}

/// A group of cells or sensors that share a message, from 0 up to `COUNT`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Group<const COUNT: u8>(u8);

/// Two of the 48 cells of a pack: group 0 has cells 0 and 1. Cell 0 is the
/// one at the pack negative.
pub type VoltageGroup = Group<24>;
/// Four of the 12 temperature sensors of a pack: group 0 has sensors 0 to
/// 3. Sensors 0 and 1 are in the module at the pack negative.
pub type TemperatureGroup = Group<3>;

impl<const COUNT: u8> Group<COUNT> {
    pub const COUNT: u8 = COUNT;

    /// `None` from `COUNT`.
    pub const fn new(group: u8) -> Option<Self> {
        if group < COUNT {
            Some(Self(group))
        } else {
            None
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A few of the cell voltages or temperatures of a pack, to log and show.
/// Nothing in the car acts on them.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 | Index: 0 to 23 for a [`VoltageGroup`], 24 to 26 for a [`TemperatureGroup`] |
/// | 1 to 4 | Two voltages or four temperatures, as in [`CellExtremes`] |
/// | 5 | Reserved |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CellValues {
    Voltages(VoltageGroup, [Option<CellVoltage>; 2]),
    Temperatures(TemperatureGroup, [Option<Celsius>; 4]),
}

impl Content for CellValues {
    fn to_bytes(self) -> [u8; 6] {
        match self {
            Self::Voltages(group, [first, second]) => {
                let [a, b] = CellVoltage::encode(first);
                let [c, d] = CellVoltage::encode(second);
                [group.get(), a, b, c, d, 0]
            }
            Self::Temperatures(group, temperatures) => {
                let [a, b, c, d] = temperatures.map(Celsius::encode);
                [VoltageGroup::COUNT + group.get(), a, b, c, d, 0]
            }
        }
    }

    fn from_bytes([index, a, b, c, d, _]: [u8; 6]) -> Result<Self, Error> {
        if let Some(group) = VoltageGroup::new(index) {
            return Ok(Self::Voltages(
                group,
                [CellVoltage::decode([a, b]), CellVoltage::decode([c, d])],
            ));
        }

        TemperatureGroup::new(index - VoltageGroup::COUNT)
            .map(|group| Self::Temperatures(group, [a, b, c, d].map(Celsius::decode)))
            .ok_or(Error::BadValue)
    }
}

#[cfg(test)]
mod tests {
    //! The CRC bytes come from a separate implementation in Python.

    use super::*;
    use crate::tests::sealed;
    use crate::{AliveCounter, BMS_STATUS_BASE_ID, Message};
    use ecu_core::{Milliamperes, Millivolts};

    fn assert_bytes(message: Message, id: u16, counter: u8, bytes: [u8; 8]) {
        let counter = AliveCounter::new(counter);

        assert_eq!(message.id(), id);
        assert_eq!(message.encode(counter), bytes);
        assert_eq!(Message::decode(id, &bytes), Ok((message, counter)));
    }

    fn status(content: [u8; 6]) -> Result<BmsStatus, Error> {
        let [a, b, c, d, e, f] = content;
        let id = Bms::Front.node().get() as u16 + BMS_STATUS_BASE_ID;
        match Message::decode(id, &sealed(id, [a, b, c, d, e, f, 0]))? {
            (Message::BmsStatus(Bms::Front, status), _) => Ok(status),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn contactor_command_has_these_bytes() {
        assert_bytes(
            Message::ContactorCommand(ContactorCommand {
                front: Contactors {
                    negative: true,
                    positive: true,
                    precharge: true,
                },
                rear: RearContactors {
                    negative: true,
                    positive: false,
                },
                fault_clear: true,
                balance_to: None,
            }),
            0x100,
            1,
            [0xf4, 0, 0, 0, 0, 0, 0x01, 0x2c],
        );
        assert_bytes(
            Message::ContactorCommand(ContactorCommand {
                front: Contactors {
                    precharge: true,
                    ..Contactors::default()
                },
                rear: RearContactors {
                    negative: false,
                    positive: true,
                },
                fault_clear: false,
                balance_to: None,
            }),
            0x100,
            2,
            [0x28, 0, 0, 0, 0, 0, 0x02, 0x60],
        );
        assert_bytes(
            Message::ContactorCommand(ContactorCommand {
                front: Contactors {
                    precharge: true,
                    ..Contactors::default()
                },
                rear: RearContactors {
                    negative: false,
                    positive: true,
                },
                fault_clear: false,
                balance_to: CellVoltage::from_millivolts(3687),
            }),
            0x100,
            3,
            [0x28, 0x0e, 0x67, 0, 0, 0, 0x03, 0xdc],
        );
    }

    /// Zeros are what a VCM without the field sends, and `0xffff` is an unknown
    /// voltage in the other messages.
    #[test]
    fn a_command_without_a_target_does_not_balance() {
        for bytes in [[0, 0], [0xff, 0xff]] {
            let [high, low] = bytes;
            assert_eq!(
                ContactorCommand::from_bytes([0, high, low, 0, 0, 0]),
                Ok(ContactorCommand::default())
            );
        }

        let zero = ContactorCommand {
            balance_to: CellVoltage::from_millivolts(0),
            ..ContactorCommand::default()
        };
        assert_eq!(
            ContactorCommand::from_bytes(zero.to_bytes()),
            Ok(ContactorCommand::default())
        );
    }

    #[test]
    fn each_contactor_has_its_own_bit() {
        let open = ContactorCommand::default();
        assert_eq!(open.to_bytes(), [0; 6]);

        let mut commands = [open; 6];
        commands[0].front.negative = true;
        commands[1].front.positive = true;
        commands[2].front.precharge = true;
        commands[3].rear.negative = true;
        commands[4].rear.positive = true;
        commands[5].fault_clear = true;

        for (command, bit) in commands.into_iter().zip([7, 6, 5, 4, 3, 2]) {
            assert_eq!(command.to_bytes(), [1 << bit, 0, 0, 0, 0, 0]);
            assert_eq!(
                ContactorCommand::from_bytes(command.to_bytes()),
                Ok(command)
            );
        }
    }

    #[test]
    fn reserved_bits_of_the_command_close_nothing() {
        assert_eq!(
            ContactorCommand::from_bytes([0x03, 0, 0, 0xff, 0xff, 0xff]),
            Ok(ContactorCommand::default())
        );
    }

    #[test]
    fn each_bms_takes_its_own_part_of_the_command() {
        let command = ContactorCommand {
            front: Contactors {
                negative: true,
                positive: false,
                precharge: true,
            },
            rear: RearContactors {
                negative: false,
                positive: true,
            },
            fault_clear: false,
            balance_to: None,
        };

        assert_eq!(command.contactors(Bms::Front), command.front);
        assert_eq!(
            command.contactors(Bms::Rear),
            Contactors {
                negative: false,
                positive: true,
                precharge: false,
            }
        );
    }

    #[test]
    fn bms_status_has_these_bytes() {
        assert_bytes(
            Message::BmsStatus(
                Bms::Front,
                BmsStatus {
                    state: BmsState::Tripped(TripReason::CurrentHigh),
                    contactors: Contactors {
                        negative: false,
                        positive: true,
                        precharge: true,
                    },
                    safe_power: true,
                    stack_voltage_fault: true,
                    contact_mismatch: false,
                    open_request: Some(OpenReason::CurrentHigh),
                    discharge_limit: CurrentLimit::from_deciamperes(3000).unwrap(),
                    charge_limit: CurrentLimit::from_deciamperes(105).unwrap(),
                    state_of_charge: StateOfCharge::from_half_percent(153),
                },
            ),
            0x111,
            4,
            [0x9e, 0x54, 0xbb, 0x80, 0x69, 0x99, 0x04, 0x62],
        );
    }

    #[test]
    fn every_flag_of_the_status_has_its_own_bit() {
        let mut flags = [BmsStatus {
            state: BmsState::Following,
            ..BmsStatus::default()
        }; 6];
        flags[0].contactors.negative = true;
        flags[1].contactors.positive = true;
        flags[2].contactors.precharge = true;
        flags[3].safe_power = true;
        flags[4].stack_voltage_fault = true;
        flags[5].contact_mismatch = true;

        for (flag, bit) in flags.into_iter().zip([5, 4, 3, 2, 1, 0]) {
            assert_eq!(flag.to_bytes(), [1 << bit, 0, 0, 0, 0, 0xff]);
            assert_eq!(BmsStatus::from_bytes(flag.to_bytes()), Ok(flag));
        }
    }

    #[test]
    fn every_state_and_reason_round_trips() {
        let states = [
            BmsState::Following,
            BmsState::Blocked(BlockReason::CommandLost),
            BmsState::Blocked(BlockReason::SafePowerLost),
            BmsState::Blocked(BlockReason::Started),
            BmsState::Blocked(BlockReason::NotPrecharged),
            BmsState::Blocked(BlockReason::Other),
            BmsState::Tripped(TripReason::CurrentHigh),
            BmsState::Tripped(TripReason::OpenRequestIgnored),
            BmsState::Tripped(TripReason::Other),
        ];
        let requests = [
            None,
            Some(OpenReason::CellVoltageHigh),
            Some(OpenReason::CellVoltageLow),
            Some(OpenReason::TemperatureHigh),
            Some(OpenReason::TemperatureLow),
            Some(OpenReason::CurrentHigh),
            Some(OpenReason::MeasurementLost),
            Some(OpenReason::Other),
        ];

        for state in states {
            for open_request in requests {
                let expected = BmsStatus {
                    state,
                    open_request,
                    ..BmsStatus::default()
                };
                assert_eq!(status(expected.to_bytes()), Ok(expected));
            }
        }
    }

    /// A BMS with newer firmware must not look like one that is lost.
    #[test]
    fn an_unknown_reason_still_counts() {
        assert_eq!(
            status([0x00, 0xe0, 0, 0, 0, 0xff]).unwrap().open_request,
            Some(OpenReason::Other)
        );
        assert_eq!(
            status([0x40, 0x0e, 0, 0, 0, 0xff]).unwrap().state,
            BmsState::Blocked(BlockReason::Other)
        );
        for reason in [0x00, 0x01, 0x03, 0x0e] {
            assert_eq!(
                status([0x80, reason, 0, 0, 0, 0xff]).unwrap().state,
                BmsState::Tripped(TripReason::Other)
            );
        }
    }

    #[test]
    fn unknown_values_of_the_status_are_rejected() {
        assert_eq!(status([0xc0, 0, 0, 0, 0, 0xff]), Err(Error::BadValue));
        assert_eq!(status([0, 0, 0, 0, 0, 201]), Err(Error::BadValue));
    }

    #[test]
    fn the_reason_of_a_start_has_this_code() {
        let bytes = BmsStatus::default().to_bytes();

        assert_eq!(bytes, [0x40, 0x03, 0, 0, 0, 0xff]);
    }

    #[test]
    fn a_block_without_precharge_has_this_code() {
        let status = BmsStatus {
            state: BmsState::Blocked(BlockReason::NotPrecharged),
            ..BmsStatus::default()
        };

        assert_eq!(status.to_bytes(), [0x40, 0x04, 0, 0, 0, 0xff]);
    }

    #[test]
    fn the_default_status_is_blocked_and_allows_no_current() {
        let status = BmsStatus::default();

        assert_eq!(status.state, BmsState::Blocked(BlockReason::Started));
        assert_eq!(status.discharge_limit, CurrentLimit::ZERO);
        assert_eq!(status.charge_limit, CurrentLimit::ZERO);
    }

    #[test]
    fn the_two_limits_do_not_mix() {
        let limits = [CurrentLimit::ZERO, CurrentLimit::MAX];

        for first in limits {
            for second in limits {
                let bytes = CurrentLimit::encode_pair(first, second);
                assert_eq!(CurrentLimit::decode_pair(bytes), (first, second));
            }
        }
    }

    #[test]
    fn bms_measurements_have_these_bytes() {
        assert_bytes(
            Message::BmsMeasurements(
                Bms::Front,
                BmsMeasurements {
                    stack: PackVoltage::from_centivolts(17_760),
                    output: PackVoltage::from_centivolts(17_755),
                    current: StringCurrent::from_deciamperes(-123),
                },
            ),
            0x121,
            5,
            [0x45, 0x60, 0x45, 0x5b, 0xff, 0x85, 0x05, 0xe6],
        );
        assert_bytes(
            Message::BmsMeasurements(
                Bms::Rear,
                BmsMeasurements {
                    stack: PackVoltage::from_centivolts(17_760),
                    output: None,
                    current: None,
                },
            ),
            0x122,
            6,
            [0x45, 0x60, 0xff, 0xff, 0x80, 0x00, 0x06, 0xe3],
        );
    }

    #[test]
    fn cell_extremes_have_these_bytes() {
        assert_bytes(
            Message::CellExtremes(
                Bms::Front,
                CellExtremes {
                    min_voltage: CellVoltage::from_millivolts(3687),
                    max_voltage: CellVoltage::from_millivolts(3702),
                    min_temperature: Celsius::from_degrees(-5),
                    max_temperature: Celsius::from_degrees(21),
                },
            ),
            0x201,
            7,
            [0x0e, 0x67, 0x0e, 0x76, 0xfb, 0x15, 0x07, 0xa8],
        );
    }

    #[test]
    fn cell_values_have_these_bytes() {
        assert_bytes(
            Message::CellValues(
                Bms::Rear,
                CellValues::Voltages(
                    VoltageGroup::new(23).unwrap(),
                    [CellVoltage::from_millivolts(3700), None],
                ),
            ),
            0x302,
            8,
            [0x17, 0x0e, 0x74, 0xff, 0xff, 0x00, 0x08, 0x5b],
        );
        assert_bytes(
            Message::CellValues(
                Bms::Rear,
                CellValues::Temperatures(
                    TemperatureGroup::new(2).unwrap(),
                    [
                        Celsius::from_degrees(21),
                        Celsius::from_degrees(-5),
                        None,
                        Celsius::from_degrees(22),
                    ],
                ),
            ),
            0x302,
            9,
            [0x1a, 0x15, 0xfb, 0x80, 0x16, 0x00, 0x09, 0xff],
        );
    }

    #[test]
    fn an_index_after_the_last_group_is_rejected() {
        for index in 0..=u8::MAX {
            assert_eq!(
                CellValues::from_bytes([index, 0, 0, 0, 0, 0]).is_ok(),
                index < 27
            );
        }
        assert_eq!(VoltageGroup::new(24), None);
        assert_eq!(TemperatureGroup::new(3), None);
    }

    #[test]
    fn the_unknown_marks_are_not_values() {
        assert_eq!(PackVoltage::from_centivolts(u16::MAX), None);
        assert_eq!(CellVoltage::from_millivolts(u16::MAX), None);
        assert_eq!(StringCurrent::from_deciamperes(i16::MIN), None);
        assert_eq!(Celsius::from_degrees(i8::MIN), None);
        assert_eq!(CurrentLimit::from_deciamperes(4096), None);
    }

    /// A value out of range stops at the end of the field and never turns into
    /// the mark for an unknown value.
    #[test]
    fn conversions_from_units_saturate() {
        let huge = Millivolts::new(u32::MAX);
        assert_eq!(PackVoltage::from(huge), PackVoltage::MAX);
        assert_eq!(
            PackVoltage::from(Millivolts::new(655_350)),
            PackVoltage::MAX
        );
        assert_eq!(CellVoltage::from(huge), CellVoltage::MAX);
        assert_eq!(CellVoltage::from(Millivolts::new(65_535)), CellVoltage::MAX);

        let (low, high) = (Milliamperes::new(i32::MIN), Milliamperes::new(i32::MAX));
        assert_eq!(StringCurrent::from(low).as_deciamperes(), -i16::MAX);
        assert_eq!(StringCurrent::from(high).as_deciamperes(), i16::MAX);
        assert_eq!(CurrentLimit::from(low), CurrentLimit::ZERO);
        assert_eq!(CurrentLimit::from(high), CurrentLimit::MAX);
    }

    #[test]
    fn conversions_keep_the_unit() {
        let voltage = PackVoltage::from(Millivolts::new(177_609));
        assert_eq!(voltage.as_centivolts(), 17_760);
        assert_eq!(Millivolts::from(voltage), Millivolts::new(177_600));

        let cell = CellVoltage::from(Millivolts::new(3_701));
        assert_eq!(Millivolts::from(cell), Millivolts::new(3_701));

        let current = StringCurrent::from(Milliamperes::new(-12_399));
        assert_eq!(current.as_deciamperes(), -123);
        assert_eq!(Milliamperes::from(current), Milliamperes::new(-12_300));

        let limit = CurrentLimit::from(Milliamperes::new(10_599));
        assert_eq!(limit.as_deciamperes(), 105);
        assert_eq!(Milliamperes::from(limit), Milliamperes::new(10_500));
    }

    /// The codes are written out here, so that a change of one fails.
    #[test]
    fn the_reasons_have_these_codes() {
        for (code, reason) in [
            (1, OpenReason::CellVoltageHigh),
            (2, OpenReason::CellVoltageLow),
            (3, OpenReason::TemperatureHigh),
            (4, OpenReason::TemperatureLow),
            (5, OpenReason::CurrentHigh),
            (6, OpenReason::MeasurementLost),
            (15, OpenReason::Other),
        ] {
            assert_eq!(reason as u8, code);
        }
        for (code, reason) in [
            (1, BlockReason::CommandLost),
            (2, BlockReason::SafePowerLost),
            (3, BlockReason::Started),
            (4, BlockReason::NotPrecharged),
            (15, BlockReason::Other),
        ] {
            assert_eq!(reason as u8, code);
        }
        for (code, reason) in [
            (4, TripReason::CurrentHigh),
            (5, TripReason::OpenRequestIgnored),
            (15, TripReason::Other),
        ] {
            assert_eq!(reason as u8, code);
        }
    }
}
