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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum OpenReason {
    CellVoltageHigh = 1,
    CellVoltageLow = 2,
    TemperatureHigh = 3,
    TemperatureLow = 4,
    CurrentHigh = 5,
    /// The isoSPI chain, the shunt, or the front BMS's current on the rear
    /// BMS.
    MeasurementLost = 6,
    /// A reason that this version does not know.
    Other = 15,
}

impl OpenReason {
    /// `None` for 0, no request. A newer BMS may have reasons that this
    /// version lacks. They still count as a request.
    const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => return None,
            1 => Self::CellVoltageHigh,
            2 => Self::CellVoltageLow,
            3 => Self::TemperatureHigh,
            4 => Self::TemperatureLow,
            5 => Self::CurrentHigh,
            6 => Self::MeasurementLost,
            _ => Self::Other,
        })
    }
}

/// Why a BMS ignores close commands. The `contactors` wiki page says what
/// releases it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::CommandLost,
            2 => Self::SafePowerLost,
            3 => Self::Started,
            4 => Self::NotPrecharged,
            _ => Self::Other,
        }
    }
}

/// Why a BMS opened its outputs to protect its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum TripReason {
    CellVoltageHigh = 1,
    CellVoltageLow = 2,
    TemperatureHigh = 3,
    CurrentHigh = 4,
    /// The VCM still commanded an output closed 1 s after the open request.
    OpenRequestIgnored = 5,
    /// A reason that this version does not know.
    Other = 15,
}

impl TripReason {
    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::CellVoltageHigh,
            2 => Self::CellVoltageLow,
            3 => Self::TemperatureHigh,
            4 => Self::CurrentHigh,
            5 => Self::OpenRequestIgnored,
            _ => Self::Other,
        }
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

    const fn from_codes(state: u8, reason: u8) -> Result<Self, Error> {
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
    /// Always `None` from the rear BMS, which has no shunt.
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

/// The charge that has left the battery, as a sum that the front BMS counts
/// from its start, in mA·s. Positive out of the battery, negative into it, as
/// [`StringCurrent`]. Both BMS controllers use it to estimate the state of
/// charge.
///
/// The sum wraps, so only the difference between two of them has a meaning.
/// Every value is valid, and there is no mark for an unknown one.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 3 | The sum, signed, 1 mA·s per bit |
/// | 4 to 5 | Reserved |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StringCharge(i32);

impl StringCharge {
    pub const fn from_milliampere_seconds(sum: i32) -> Self {
        Self(sum)
    }

    pub const fn as_milliampere_seconds(self) -> i32 {
        self.0
    }

    /// The charge out of the battery since `earlier`, negative for charge
    /// into it. Right across the wrap, as long as less than 2³¹ mA·s, or
    /// 596 Ah, has flowed between the two.
    pub const fn milliampere_seconds_since(self, earlier: Self) -> i32 {
        self.0.wrapping_sub(earlier.0)
    }
}

impl Content for StringCharge {
    fn to_bytes(self) -> [u8; 6] {
        let [a, b, c, d] = self.0.to_be_bytes();

        [a, b, c, d, 0, 0]
    }

    fn from_bytes([a, b, c, d, ..]: [u8; 6]) -> Result<Self, Error> {
        Ok(Self(i32::from_be_bytes([a, b, c, d])))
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
