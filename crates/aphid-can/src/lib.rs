//! Messages between the DIY ECUs on Aphid-CAN, the vehicle bus.
//!
//! The bus runs classic CAN at 500 kbit/s with standard identifiers. Fields
//! of more than one byte are big-endian.
//!
//! An identifier is a base plus the [`NodeId`] of the sender in the low four
//! bits. Only the live data of the VCM uses those bits for the message:
//!
//! | Identifier | Message | Sender |
//! | --- | --- | --- |
//! | 0x100 | [`ContactorCommand`] | VCM |
//! | 0x110 + node | [`BmsStatus`] | Each BMS |
//! | 0x120 + node | [`BmsMeasurements`] | Each BMS |
//! | 0x200 + node | [`CellExtremes`] | Each BMS |
//! | 0x300 + node | [`CellVoltages`] | Each BMS |
//! | 0x310 + node | [`CellTemperatures`] | Each BMS |
//! | 0x600 | [`VehicleStatus`] | VCM |
//! | 0x610 | [`TripStatus`] | VCM |
//! | 0x620 | [`FaultStatus`] | VCM |
//! | 0x630 to 0x635 | The live data in [`vcm`] | VCM |
//!
//! 0x700 to 0x71f belong to the parameter protocol, in `parameters`.
//! 0x7b0 to 0x7be and those from 0x7ce belong to `boot-protocol`.
//!
//! Every message is eight bytes and ends the same way:
//!
//! | Byte | Content |
//! | --- | --- |
//! | 6 | Alive counter in bits 3 to 0, bits 7 to 4 reserved |
//! | 7 | CRC-8/AUTOSAR over the identifier, high byte first, and bytes 0 to 6 |
//!
//! The identifier is part of the CRC, so a frame cannot pass as another
//! message. Reserved bits are sent as zero and ignored by the decoder, so
//! that a later version can use them.
//!
//! An identifier keeps its meaning for good. A message with an incompatible
//! layout, scale or unit gets a new identifier, and the old one is not used
//! again. A unit with another version then misses the message and does not read
//! a wrong value from it.

#![no_std]

mod bms;
mod fault;
mod fault_record;
mod feed;
mod field;
mod quantity;
pub mod vcm;

pub use bms::{
    BlockReason, Bms, BmsMeasurements, BmsState, BmsStatus, CellExtremes, CellTemperatures,
    CellVoltages, ContactorCommand, Contactors, Group, OpenReason, RearContactors, ReasonText,
    TemperatureGroup, TripReason, VoltageGroup,
};
pub use boot_protocol::NodeId;
pub use fault::{BmsReason, Fault, FaultCode, FaultReport, FaultStatus, FaultText, Severity};
pub use fault_record::FaultRecord;
pub use feed::{Feed, Numbered};
pub use field::{Bits, Field, FieldText, Format, Named, Reading};
pub use quantity::{CellVoltage, Celsius, CurrentLimit, PackVoltage, StateOfCharge, StringCurrent};

use ecu_core::{Distance, Power, Speed};
use field::Entry;
use strum::FromRepr;

/// [`ContactorCommand`], VCM to both BMS controllers, every
/// [`CONTACTOR_COMMAND_PERIOD_MS`]. The lowest identifier on the bus, so it
/// wins the arbitration.
pub const CONTACTOR_COMMAND_ID: u16 = 0x100;
/// [`BmsStatus`], `BMS_STATUS_BASE_ID + node`, every
/// [`BMS_STATUS_PERIOD_MS`].
pub const BMS_STATUS_BASE_ID: u16 = 0x110;
/// [`BmsMeasurements`], `BMS_MEASUREMENTS_BASE_ID + node`, every
/// [`BMS_MEASUREMENTS_PERIOD_MS`].
pub const BMS_MEASUREMENTS_BASE_ID: u16 = 0x120;
/// [`CellExtremes`], `CELL_EXTREMES_BASE_ID + node`, every
/// [`CELL_EXTREMES_PERIOD_MS`].
pub const CELL_EXTREMES_BASE_ID: u16 = 0x200;
/// [`CellVoltages`], `CELL_VOLTAGES_BASE_ID + node`, one group every
/// [`CELL_VOLTAGES_PERIOD_MS`]. All 24 groups take 480 ms.
pub const CELL_VOLTAGES_BASE_ID: u16 = 0x300;
/// [`CellTemperatures`], `CELL_TEMPERATURES_BASE_ID + node`, one group every
/// [`CELL_TEMPERATURES_PERIOD_MS`]. All 3 groups take 600 ms.
pub const CELL_TEMPERATURES_BASE_ID: u16 = 0x310;
/// [`VehicleStatus`], VCM to the display, every [`VEHICLE_STATUS_PERIOD_MS`].
pub const VEHICLE_STATUS_ID: u16 = 0x600;
/// [`TripStatus`], VCM to the display, every [`TRIP_STATUS_PERIOD_MS`].
pub const TRIP_STATUS_ID: u16 = 0x610;
/// [`FaultStatus`], VCM to the display and the manager, every
/// [`FAULT_STATUS_PERIOD_MS`].
pub const FAULT_STATUS_ID: u16 = 0x620;
/// [`vcm::State`], VCM to the manager, every [`VCM_STATE_PERIOD_MS`].
pub const VCM_STATE_ID: u16 = 0x630;
/// [`vcm::Motion`], every [`VCM_MOTION_PERIOD_MS`].
pub const VCM_MOTION_ID: u16 = 0x631;
/// [`vcm::Accelerator`], every [`VCM_ACCELERATOR_PERIOD_MS`].
pub const VCM_ACCELERATOR_ID: u16 = 0x632;
/// [`vcm::Supervisor`], every [`VCM_SUPERVISOR_PERIOD_MS`].
pub const VCM_SUPERVISOR_ID: u16 = 0x633;
/// [`vcm::Voltages`], every [`VCM_VOLTAGES_PERIOD_MS`].
pub const VCM_VOLTAGES_ID: u16 = 0x634;
/// [`vcm::Loads`], every [`VCM_LOADS_PERIOD_MS`].
pub const VCM_LOADS_ID: u16 = 0x635;

pub const CONTACTOR_COMMAND_PERIOD_MS: u32 = 10;
pub const BMS_STATUS_PERIOD_MS: u32 = 10;
pub const BMS_MEASUREMENTS_PERIOD_MS: u32 = 10;
pub const CELL_EXTREMES_PERIOD_MS: u32 = 100;
pub const CELL_VOLTAGES_PERIOD_MS: u32 = 20;
pub const CELL_TEMPERATURES_PERIOD_MS: u32 = 200;
pub const VEHICLE_STATUS_PERIOD_MS: u32 = 50;
pub const TRIP_STATUS_PERIOD_MS: u32 = 200;
pub const FAULT_STATUS_PERIOD_MS: u32 = 200;
pub const VCM_STATE_PERIOD_MS: u32 = 100;
pub const VCM_MOTION_PERIOD_MS: u32 = 50;
pub const VCM_ACCELERATOR_PERIOD_MS: u32 = 100;
pub const VCM_SUPERVISOR_PERIOD_MS: u32 = 100;
pub const VCM_VOLTAGES_PERIOD_MS: u32 = 200;
pub const VCM_LOADS_PERIOD_MS: u32 = 200;

const CRC: crc::Crc<u8, crc::NoTable> = crc::Crc::<u8, crc::NoTable>::new(&crc::CRC_8_AUTOSAR);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The frame is not eight bytes long.
    BadDlc,
    /// The CRC in the last byte does not match.
    BadCrc,
    /// A field holds a value that this version does not know.
    BadValue,
    /// Not a message this crate decodes.
    UnknownFrame,
}

/// What a message says, as bytes 0 to 5 of its frame. [`Message`] adds the
/// alive counter and the CRC. The trait is private, so that the only way in
/// from a frame is [`Message::decode`], which checks the CRC.
trait Content: Copy + 'static {
    /// The layout of the message and what it means, in the order to show it in.
    /// The bits without an entry are reserved. The tables on the `aphid-can` wiki
    /// page come from this, and the tests compare it with
    /// [`Content::from_bytes`].
    ///
    /// A message has the same fields every time. One without a value is
    /// [`Reading::Unknown`] or [`Reading::NONE`].
    const FIELDS: &'static [Entry<Self>];

    /// Reserved bits are zero.
    fn to_bytes(self) -> [u8; 6];

    /// [`Error::BadValue`] if a field holds a value that this version does
    /// not know. Reserved bits are ignored.
    fn from_bytes(data: [u8; 6]) -> Result<Self, Error>;

    /// The entry at `index` in [`Content::FIELDS`], without its value.
    fn text(index: usize) -> Option<FieldText> {
        Self::FIELDS.get(index).map(Entry::text)
    }

    fn field(&self, index: usize) -> Option<Field> {
        Self::FIELDS.get(index).map(|entry| entry.of(self))
    }
}

/// Counts the messages of one kind, from 0 to 15 and around. A receiver
/// that sees the same count twice has not received a new message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AliveCounter(u8);

impl AliveCounter {
    const MASK: u8 = 0x0f;

    /// The low four bits of `count`.
    pub const fn new(count: u8) -> Self {
        Self(count & Self::MASK)
    }

    pub const fn get(self) -> u8 {
        self.0
    }

    /// The count of the message after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self::new(self.0 + 1)
    }
}

/// What the car is doing, as the driver sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum VehicleState {
    /// The VCM is awake and the car cannot drive.
    #[default]
    Standby = 0,
    /// The car drives when a direction is selected. Also while driving.
    Ready = 1,
    /// The charge cable is connected.
    Charging = 2,
    /// The VCM has latched a fault that stops the car from driving.
    Fault = 3,
}

impl Named for VehicleState {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::Standby => "Standby",
            Self::Ready => "Ready",
            Self::Charging => "Charging",
            Self::Fault => "Fault",
        }
    }
}

impl TryFrom<u8> for VehicleState {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

/// The direction the VCM has selected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "postcard",
    derive(postcard::experimental::max_size::MaxSize)
)]
#[repr(u8)]
pub enum Direction {
    #[default]
    Neutral = 0,
    Drive = 1,
    Reverse = 2,
}

impl Named for Direction {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::Drive => "Drive",
            Self::Reverse => "Reverse",
        }
    }
}

impl TryFrom<u8> for Direction {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

/// What the display shows while driving.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct VehicleStatus {
    /// Never negative. `direction` says which way the car goes.
    pub speed: Speed,
    /// `None` until both BMS controllers have reported.
    pub state_of_charge: Option<StateOfCharge>,
    pub state: VehicleState,
    pub direction: Direction,
}

impl Content for VehicleStatus {
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Speed",
            description: "Without a direction.",
            bits: Bits::bytes(0, 2),
            format: Format::number("0.1 km/h", &[]),
            reading: |status| status.speed.into(),
        },
        Entry {
            name: "State of charge",
            description: "Unknown until both BMS have reported.",
            bits: Bits::bytes(4, 1),
            format: Format::number("0.5 %", &[(0xff, "Unknown")]),
            reading: |status| status.state_of_charge.into(),
        },
        Entry {
            name: "State",
            description: "What the car is doing, as the driver sees it.",
            bits: Bits::within(5, 7, 4),
            format: Format::codes::<VehicleState>(),
            reading: |status| status.state.into(),
        },
        Entry {
            name: "Direction",
            description: "The direction that the VCM has selected.",
            bits: Bits::within(5, 3, 2),
            format: Format::codes::<Direction>(),
            reading: |status| status.direction.into(),
        },
    ];

    fn to_bytes(self) -> [u8; 6] {
        let [speed_high, speed_low] = self.speed.as_deci_kmh().to_be_bytes();

        [
            speed_high,
            speed_low,
            0,
            0,
            StateOfCharge::encode(self.state_of_charge),
            (self.state as u8) << 4 | (self.direction as u8) << 2,
        ]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [speed_high, speed_low, _, _, charge, state] = data;

        Ok(Self {
            speed: Speed::from_deci_kmh(u16::from_be_bytes([speed_high, speed_low])),
            state_of_charge: StateOfCharge::decode(charge)?,
            state: VehicleState::try_from(state >> 4)?,
            direction: Direction::try_from(state >> 2 & 0x03)?,
        })
    }
}

/// What the display shows that changes slowly: the power of the battery, while
/// charging, and the odometer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TripStatus {
    /// Positive out of the battery, negative while charging.
    pub power: Power,
    /// `None` when the VCM could not read what it had stored.
    pub odometer: Option<Distance>,
}

impl TripStatus {
    /// Stands for an unknown odometer. As a reading it would be 4.29 million km.
    const UNKNOWN_ODOMETER: u32 = u32::MAX;

    fn encode_odometer(odometer: Option<Distance>) -> u32 {
        odometer.map_or(Self::UNKNOWN_ODOMETER, Distance::as_metres)
    }

    fn decode_odometer(metres: u32) -> Option<Distance> {
        (metres != Self::UNKNOWN_ODOMETER).then_some(Distance::from_metres(metres))
    }
}

impl Content for TripStatus {
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Battery power",
            description: "Positive out of the battery, negative while charging.",
            bits: Bits::bytes(0, 2),
            format: Format::signed("0.01 kW", &[]),
            reading: |status| status.power.into(),
        },
        Entry {
            name: "Odometer",
            description: "Unknown when the VCM could not read what it had stored.",
            bits: Bits::bytes(2, 4),
            format: Format::number("0.001 km", &[(0xffff_ffff, "Unknown")]),
            reading: |status| status.odometer.into(),
        },
    ];

    fn to_bytes(self) -> [u8; 6] {
        let [high, low] = self.power.as_decawatts().to_be_bytes();
        let [a, b, c, d] = Self::encode_odometer(self.odometer).to_be_bytes();

        [high, low, a, b, c, d]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [high, low, a, b, c, d] = data;

        Ok(Self {
            power: Power::from_decawatts(i16::from_be_bytes([high, low])),
            odometer: Self::decode_odometer(u32::from_be_bytes([a, b, c, d])),
        })
    }
}

/// Which message an identifier stands for, and which BMS sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ContactorCommand,
    BmsStatus(Bms),
    BmsMeasurements(Bms),
    CellExtremes(Bms),
    CellVoltages(Bms),
    CellTemperatures(Bms),
    VehicleStatus,
    TripStatus,
    FaultStatus,
    VcmState,
    VcmMotion,
    VcmAccelerator,
    VcmSupervisor,
    VcmVoltages,
    VcmLoads,
}

impl Kind {
    pub const fn id(self) -> u16 {
        let (base, bms) = match self {
            Self::ContactorCommand => return CONTACTOR_COMMAND_ID,
            Self::VehicleStatus => return VEHICLE_STATUS_ID,
            Self::TripStatus => return TRIP_STATUS_ID,
            Self::FaultStatus => return FAULT_STATUS_ID,
            Self::VcmState => return VCM_STATE_ID,
            Self::VcmMotion => return VCM_MOTION_ID,
            Self::VcmAccelerator => return VCM_ACCELERATOR_ID,
            Self::VcmSupervisor => return VCM_SUPERVISOR_ID,
            Self::VcmVoltages => return VCM_VOLTAGES_ID,
            Self::VcmLoads => return VCM_LOADS_ID,
            Self::BmsStatus(bms) => (BMS_STATUS_BASE_ID, bms),
            Self::BmsMeasurements(bms) => (BMS_MEASUREMENTS_BASE_ID, bms),
            Self::CellExtremes(bms) => (CELL_EXTREMES_BASE_ID, bms),
            Self::CellVoltages(bms) => (CELL_VOLTAGES_BASE_ID, bms),
            Self::CellTemperatures(bms) => (CELL_TEMPERATURES_BASE_ID, bms),
        };
        base + bms.node().get() as u16
    }

    /// The name of the message on the `aphid-can` wiki page.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ContactorCommand => "Contactor command",
            Self::BmsStatus(_) => "BMS status",
            Self::BmsMeasurements(_) => "BMS measurements",
            Self::CellExtremes(_) => "Cell extremes",
            Self::CellVoltages(_) => "Cell voltages",
            Self::CellTemperatures(_) => "Cell temperatures",
            Self::VehicleStatus => "Vehicle status",
            Self::TripStatus => "Trip status",
            Self::FaultStatus => "Fault status",
            Self::VcmState => "VCM state",
            Self::VcmMotion => "VCM motion",
            Self::VcmAccelerator => "VCM accelerator",
            Self::VcmSupervisor => "VCM supervisor",
            Self::VcmVoltages => "VCM voltages",
            Self::VcmLoads => "VCM loads",
        }
    }

    /// The layout of the message, in the order to show it in.
    pub fn fields(self) -> impl Iterator<Item = FieldText> {
        (0..).map_while(move |index| self.field(index))
    }

    fn field(self, index: usize) -> Option<FieldText> {
        match self {
            Self::ContactorCommand => ContactorCommand::text(index),
            Self::BmsStatus(_) => BmsStatus::text(index),
            Self::BmsMeasurements(_) => BmsMeasurements::text(index),
            Self::CellExtremes(_) => CellExtremes::text(index),
            Self::CellVoltages(_) => CellVoltages::text(index),
            Self::CellTemperatures(_) => CellTemperatures::text(index),
            Self::VehicleStatus => VehicleStatus::text(index),
            Self::TripStatus => TripStatus::text(index),
            Self::FaultStatus => FaultStatus::text(index),
            Self::VcmState => vcm::State::text(index),
            Self::VcmMotion => vcm::Motion::text(index),
            Self::VcmAccelerator => vcm::Accelerator::text(index),
            Self::VcmSupervisor => Option::<vcm::Supervisor>::text(index),
            Self::VcmVoltages => vcm::Voltages::text(index),
            Self::VcmLoads => vcm::Loads::text(index),
        }
    }

    /// How often the message is sent.
    pub const fn period_ms(self) -> u32 {
        match self {
            Self::ContactorCommand => CONTACTOR_COMMAND_PERIOD_MS,
            Self::BmsStatus(_) => BMS_STATUS_PERIOD_MS,
            Self::BmsMeasurements(_) => BMS_MEASUREMENTS_PERIOD_MS,
            Self::CellExtremes(_) => CELL_EXTREMES_PERIOD_MS,
            Self::CellVoltages(_) => CELL_VOLTAGES_PERIOD_MS,
            Self::CellTemperatures(_) => CELL_TEMPERATURES_PERIOD_MS,
            Self::VehicleStatus => VEHICLE_STATUS_PERIOD_MS,
            Self::TripStatus => TRIP_STATUS_PERIOD_MS,
            Self::FaultStatus => FAULT_STATUS_PERIOD_MS,
            Self::VcmState => VCM_STATE_PERIOD_MS,
            Self::VcmMotion => VCM_MOTION_PERIOD_MS,
            Self::VcmAccelerator => VCM_ACCELERATOR_PERIOD_MS,
            Self::VcmSupervisor => VCM_SUPERVISOR_PERIOD_MS,
            Self::VcmVoltages => VCM_VOLTAGES_PERIOD_MS,
            Self::VcmLoads => VCM_LOADS_PERIOD_MS,
        }
    }

    /// The node that sends this message.
    pub const fn sender(self) -> NodeId {
        match self {
            Self::ContactorCommand
            | Self::VehicleStatus
            | Self::TripStatus
            | Self::FaultStatus
            | Self::VcmState
            | Self::VcmMotion
            | Self::VcmAccelerator
            | Self::VcmSupervisor
            | Self::VcmVoltages
            | Self::VcmLoads => NodeId::VCM,
            Self::BmsStatus(bms)
            | Self::BmsMeasurements(bms)
            | Self::CellExtremes(bms)
            | Self::CellVoltages(bms)
            | Self::CellTemperatures(bms) => bms.node(),
        }
    }
}

impl TryFrom<u16> for Kind {
    type Error = Error;

    fn try_from(id: u16) -> Result<Self, Error> {
        let kind = match id {
            CONTACTOR_COMMAND_ID => return Ok(Self::ContactorCommand),
            VEHICLE_STATUS_ID => return Ok(Self::VehicleStatus),
            TRIP_STATUS_ID => return Ok(Self::TripStatus),
            FAULT_STATUS_ID => return Ok(Self::FaultStatus),
            VCM_STATE_ID => return Ok(Self::VcmState),
            VCM_MOTION_ID => return Ok(Self::VcmMotion),
            VCM_ACCELERATOR_ID => return Ok(Self::VcmAccelerator),
            VCM_SUPERVISOR_ID => return Ok(Self::VcmSupervisor),
            VCM_VOLTAGES_ID => return Ok(Self::VcmVoltages),
            VCM_LOADS_ID => return Ok(Self::VcmLoads),
            id => match id & !0x0f {
                BMS_STATUS_BASE_ID => Self::BmsStatus,
                BMS_MEASUREMENTS_BASE_ID => Self::BmsMeasurements,
                CELL_EXTREMES_BASE_ID => Self::CellExtremes,
                CELL_VOLTAGES_BASE_ID => Self::CellVoltages,
                CELL_TEMPERATURES_BASE_ID => Self::CellTemperatures,
                _ => return Err(Error::UnknownFrame),
            },
        };
        let node = NodeId::new((id & 0x0f) as u8).ok_or(Error::UnknownFrame)?;

        Ok(kind(Bms::try_from(node)?))
    }
}

/// The content of an Aphid-CAN message, and the BMS that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    ContactorCommand(ContactorCommand),
    BmsStatus(Bms, BmsStatus),
    BmsMeasurements(Bms, BmsMeasurements),
    CellExtremes(Bms, CellExtremes),
    CellVoltages(Bms, CellVoltages),
    CellTemperatures(Bms, CellTemperatures),
    VehicleStatus(VehicleStatus),
    TripStatus(TripStatus),
    FaultStatus(FaultStatus),
    VcmState(vcm::State),
    VcmMotion(vcm::Motion),
    VcmAccelerator(vcm::Accelerator),
    /// `None` while the supervisor is silent.
    VcmSupervisor(Option<vcm::Supervisor>),
    VcmVoltages(vcm::Voltages),
    VcmLoads(vcm::Loads),
}

impl Message {
    pub const fn kind(&self) -> Kind {
        match self {
            Self::ContactorCommand(_) => Kind::ContactorCommand,
            Self::BmsStatus(bms, _) => Kind::BmsStatus(*bms),
            Self::BmsMeasurements(bms, _) => Kind::BmsMeasurements(*bms),
            Self::CellExtremes(bms, _) => Kind::CellExtremes(*bms),
            Self::CellVoltages(bms, _) => Kind::CellVoltages(*bms),
            Self::CellTemperatures(bms, _) => Kind::CellTemperatures(*bms),
            Self::VehicleStatus(_) => Kind::VehicleStatus,
            Self::TripStatus(_) => Kind::TripStatus,
            Self::FaultStatus(_) => Kind::FaultStatus,
            Self::VcmState(_) => Kind::VcmState,
            Self::VcmMotion(_) => Kind::VcmMotion,
            Self::VcmAccelerator(_) => Kind::VcmAccelerator,
            Self::VcmSupervisor(_) => Kind::VcmSupervisor,
            Self::VcmVoltages(_) => Kind::VcmVoltages,
            Self::VcmLoads(_) => Kind::VcmLoads,
        }
    }

    pub const fn id(&self) -> u16 {
        self.kind().id()
    }

    /// The node that sends this message.
    pub const fn sender(&self) -> NodeId {
        self.kind().sender()
    }

    /// Whether this message keeps a node on Aphid-CAN awake. Only those
    /// from the VCM do. If the messages of a BMS did, the two controllers
    /// would keep each other awake.
    pub fn keeps_awake(&self) -> bool {
        self.sender() == NodeId::VCM
    }

    /// The content for a person, in the order of [`Kind::fields`].
    pub fn fields(&self) -> impl Iterator<Item = Field> {
        (0..).map_while(|index| self.field(index))
    }

    fn field(&self, index: usize) -> Option<Field> {
        match self {
            Self::ContactorCommand(command) => command.field(index),
            Self::BmsStatus(_, status) => status.field(index),
            Self::BmsMeasurements(_, measurements) => measurements.field(index),
            Self::CellExtremes(_, extremes) => extremes.field(index),
            Self::CellVoltages(_, voltages) => voltages.field(index),
            Self::CellTemperatures(_, temperatures) => temperatures.field(index),
            Self::VehicleStatus(status) => status.field(index),
            Self::TripStatus(status) => status.field(index),
            Self::FaultStatus(status) => status.field(index),
            Self::VcmState(state) => state.field(index),
            Self::VcmMotion(motion) => motion.field(index),
            Self::VcmAccelerator(accelerator) => accelerator.field(index),
            Self::VcmSupervisor(supervisor) => supervisor.field(index),
            Self::VcmVoltages(voltages) => voltages.field(index),
            Self::VcmLoads(loads) => loads.field(index),
        }
    }

    /// The payload, with `counter` and the CRC.
    pub fn encode(&self, counter: AliveCounter) -> [u8; 8] {
        let [a, b, c, d, e, f] = match self {
            Self::ContactorCommand(command) => command.to_bytes(),
            Self::BmsStatus(_, status) => status.to_bytes(),
            Self::BmsMeasurements(_, measurements) => measurements.to_bytes(),
            Self::CellExtremes(_, extremes) => extremes.to_bytes(),
            Self::CellVoltages(_, voltages) => voltages.to_bytes(),
            Self::CellTemperatures(_, temperatures) => temperatures.to_bytes(),
            Self::VehicleStatus(status) => status.to_bytes(),
            Self::TripStatus(status) => status.to_bytes(),
            Self::FaultStatus(status) => status.to_bytes(),
            Self::VcmState(state) => state.to_bytes(),
            Self::VcmMotion(motion) => motion.to_bytes(),
            Self::VcmAccelerator(accelerator) => accelerator.to_bytes(),
            Self::VcmSupervisor(supervisor) => supervisor.to_bytes(),
            Self::VcmVoltages(voltages) => voltages.to_bytes(),
            Self::VcmLoads(loads) => loads.to_bytes(),
        };
        let mut data = [a, b, c, d, e, f, counter.get(), 0];
        data[7] = Self::checksum(self.id(), &data);
        data
    }

    /// The message and its alive counter. The caller compares the counter
    /// with that of the message before it, which [`Feed`] does.
    pub fn decode(id: u16, data: &[u8]) -> Result<(Self, AliveCounter), Error> {
        let kind = Kind::try_from(id)?;
        let data: &[u8; 8] = data.try_into().map_err(|_| Error::BadDlc)?;
        let [a, b, c, d, e, f, counter, crc] = *data;
        if crc != Self::checksum(id, data) {
            return Err(Error::BadCrc);
        }

        let content = [a, b, c, d, e, f];
        let message = match kind {
            Kind::ContactorCommand => Self::ContactorCommand(Content::from_bytes(content)?),
            Kind::BmsStatus(bms) => Self::BmsStatus(bms, Content::from_bytes(content)?),
            Kind::BmsMeasurements(bms) => Self::BmsMeasurements(bms, Content::from_bytes(content)?),
            Kind::CellExtremes(bms) => Self::CellExtremes(bms, Content::from_bytes(content)?),
            Kind::CellVoltages(bms) => Self::CellVoltages(bms, Content::from_bytes(content)?),
            Kind::CellTemperatures(bms) => {
                Self::CellTemperatures(bms, Content::from_bytes(content)?)
            }
            Kind::VehicleStatus => Self::VehicleStatus(Content::from_bytes(content)?),
            Kind::TripStatus => Self::TripStatus(Content::from_bytes(content)?),
            Kind::FaultStatus => Self::FaultStatus(Content::from_bytes(content)?),
            Kind::VcmState => Self::VcmState(Content::from_bytes(content)?),
            Kind::VcmMotion => Self::VcmMotion(Content::from_bytes(content)?),
            Kind::VcmAccelerator => Self::VcmAccelerator(Content::from_bytes(content)?),
            Kind::VcmSupervisor => Self::VcmSupervisor(Content::from_bytes(content)?),
            Kind::VcmVoltages => Self::VcmVoltages(Content::from_bytes(content)?),
            Kind::VcmLoads => Self::VcmLoads(Content::from_bytes(content)?),
        };

        Ok((message, AliveCounter::new(counter)))
    }

    /// Builds a driver's frame type, such as embassy-stm32's. `None` only
    /// if the driver refuses the frame.
    pub fn to_can<F: embedded_can::Frame>(&self, counter: AliveCounter) -> Option<F> {
        F::new(
            embedded_can::StandardId::new(self.id())?,
            &self.encode(counter),
        )
    }

    /// Decodes a driver's frame. Extended and remote frames are not Aphid-CAN
    /// messages.
    pub fn from_can<F: embedded_can::Frame>(frame: &F) -> Result<(Self, AliveCounter), Error> {
        match frame.id() {
            embedded_can::Id::Standard(id) if !frame.is_remote_frame() => {
                Self::decode(id.as_raw(), frame.data())
            }
            _ => Err(Error::UnknownFrame),
        }
    }

    /// The CRC of a frame. The last byte of `data` is not part of it.
    fn checksum(id: u16, data: &[u8; 8]) -> u8 {
        let [content @ .., _] = data;
        let mut digest = CRC.digest();
        digest.update(&id.to_be_bytes());
        digest.update(content);
        digest.finalize()
    }
}

#[cfg(test)]
mod tests;
