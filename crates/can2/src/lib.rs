//! Messages between the DIY ECUs on CAN2, the vehicle bus.
//!
//! The bus runs classic CAN at 500 kbit/s with standard identifiers. Fields
//! of more than one byte are big-endian. So far the crate has the two
//! messages the VCM sends to the display. The messages between the VCM and
//! the BMS controllers are task 6duk.n3.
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

#![no_std]

mod quantity;

pub use quantity::{Power, Speed, StateOfCharge};

/// [`VehicleStatus`], VCM to the display, every [`VEHICLE_STATUS_PERIOD_MS`].
///
/// The display messages start at 0x600. The messages that control the
/// contactors go below it, so they win the arbitration.
pub const VEHICLE_STATUS_ID: u16 = 0x600;
/// [`EnergyStatus`], VCM to the display, every [`ENERGY_STATUS_PERIOD_MS`].
pub const ENERGY_STATUS_ID: u16 = 0x601;

pub const VEHICLE_STATUS_PERIOD_MS: u32 = 50;
pub const ENERGY_STATUS_PERIOD_MS: u32 = 200;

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

/// Counts the messages of one kind, from 0 to 15 and around. A receiver
/// that sees the same count twice has not received a new message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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

impl TryFrom<u8> for VehicleState {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Ok(match value {
            0 => Self::Standby,
            1 => Self::Ready,
            2 => Self::Charging,
            3 => Self::Fault,
            _ => return Err(Error::BadValue),
        })
    }
}

/// The direction the VCM has selected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Direction {
    #[default]
    Neutral = 0,
    Drive = 1,
    Reverse = 2,
}

impl TryFrom<u8> for Direction {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Ok(match value {
            0 => Self::Neutral,
            1 => Self::Drive,
            2 => Self::Reverse,
            _ => return Err(Error::BadValue),
        })
    }
}

/// What the display shows while driving.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | Speed, 0.1 km/h per bit |
/// | 2 to 3 | Distance in metres |
/// | 4 | State of charge, 0.5 % per bit, `0xff` while it is not known |
/// | 5 | [`VehicleState`] in bits 7 to 4, [`Direction`] in bits 3 to 2 |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VehicleStatus {
    /// Never negative. `direction` says which way the car goes.
    pub speed: Speed,
    /// Metres driven either way since the VCM woke, wrapping after 65535.
    /// The odometer adds the difference between two messages, so a lost
    /// message loses no distance.
    pub distance: u16,
    /// `None` until both BMS controllers have reported.
    pub state_of_charge: Option<StateOfCharge>,
    pub state: VehicleState,
    pub direction: Direction,
}

impl VehicleStatus {
    /// The byte for an unknown state of charge.
    const UNKNOWN: u8 = 0xff;

    fn to_bytes(self) -> [u8; 6] {
        let [speed_high, speed_low] = self.speed.as_deci_kmh().to_be_bytes();
        let [distance_high, distance_low] = self.distance.to_be_bytes();

        [
            speed_high,
            speed_low,
            distance_high,
            distance_low,
            self.state_of_charge
                .map_or(Self::UNKNOWN, StateOfCharge::as_half_percent),
            (self.state as u8) << 4 | (self.direction as u8) << 2,
        ]
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [
            speed_high,
            speed_low,
            distance_high,
            distance_low,
            charge,
            state,
        ] = data;

        Ok(Self {
            speed: Speed::from_deci_kmh(u16::from_be_bytes([speed_high, speed_low])),
            distance: u16::from_be_bytes([distance_high, distance_low]),
            state_of_charge: match charge {
                Self::UNKNOWN => None,
                charge => Some(StateOfCharge::from_half_percent(charge).ok_or(Error::BadValue)?),
            },
            state: VehicleState::try_from(state >> 4)?,
            direction: Direction::try_from(state >> 2 & 0x03)?,
        })
    }
}

/// The power of the battery, shown while charging.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | Power, signed, 10 W per bit |
/// | 2 to 5 | Reserved |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnergyStatus {
    /// Positive out of the battery, negative while charging.
    pub power: Power,
}

impl EnergyStatus {
    fn to_bytes(self) -> [u8; 6] {
        let [high, low] = self.power.as_decawatts().to_be_bytes();

        [high, low, 0, 0, 0, 0]
    }

    fn from_bytes(data: [u8; 6]) -> Self {
        let [high, low, ..] = data;

        Self {
            power: Power::from_decawatts(i16::from_be_bytes([high, low])),
        }
    }
}

/// The content of a CAN2 message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    VehicleStatus(VehicleStatus),
    EnergyStatus(EnergyStatus),
}

impl Message {
    pub const fn id(&self) -> u16 {
        match self {
            Self::VehicleStatus(_) => VEHICLE_STATUS_ID,
            Self::EnergyStatus(_) => ENERGY_STATUS_ID,
        }
    }

    /// The payload, with `counter` and the CRC.
    pub fn encode(&self, counter: AliveCounter) -> [u8; 8] {
        let [a, b, c, d, e, f] = match self {
            Self::VehicleStatus(status) => status.to_bytes(),
            Self::EnergyStatus(status) => status.to_bytes(),
        };
        let mut data = [a, b, c, d, e, f, counter.get(), 0];
        data[7] = Self::checksum(self.id(), &data);
        data
    }

    /// The message and its alive counter. The caller compares the counter
    /// with that of the message before it.
    pub fn decode(id: u16, data: &[u8]) -> Result<(Self, AliveCounter), Error> {
        if !matches!(id, VEHICLE_STATUS_ID | ENERGY_STATUS_ID) {
            return Err(Error::UnknownFrame);
        }

        let data: &[u8; 8] = data.try_into().map_err(|_| Error::BadDlc)?;
        let [a, b, c, d, e, f, counter, crc] = *data;
        if crc != Self::checksum(id, data) {
            return Err(Error::BadCrc);
        }

        let content = [a, b, c, d, e, f];
        let message = match id {
            VEHICLE_STATUS_ID => Self::VehicleStatus(VehicleStatus::from_bytes(content)?),
            _ => Self::EnergyStatus(EnergyStatus::from_bytes(content)),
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

    /// Decodes a driver's frame. Extended and remote frames are not CAN2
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
