//! The quantities the messages carry, each in the resolution of its field.

use crate::Error;
use ecu_core::{Fraction, Milliamperes, Millivolts};

/// A speed in 0.1 km/h, without a direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Speed(u16);

impl Speed {
    pub const ZERO: Self = Self(0);

    pub const fn from_deci_kmh(deci_kmh: u16) -> Self {
        Self(deci_kmh)
    }

    pub const fn as_deci_kmh(self) -> u16 {
        self.0
    }
}

/// How full the battery is, in 0.5 % and at most 100 %.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StateOfCharge(u8);

impl StateOfCharge {
    /// The field of a state of charge that is not known.
    const UNKNOWN: u8 = 0xff;
    pub const EMPTY: Self = Self(0);
    pub const FULL: Self = Self(200);

    /// `None` above 100 %.
    pub const fn from_half_percent(half_percent: u8) -> Option<Self> {
        if half_percent <= Self::FULL.0 {
            Some(Self(half_percent))
        } else {
            None
        }
    }

    pub const fn as_half_percent(self) -> u8 {
        self.0
    }

    pub(crate) fn encode(charge: Option<Self>) -> u8 {
        charge.map_or(Self::UNKNOWN, Self::as_half_percent)
    }

    pub(crate) fn decode(byte: u8) -> Result<Option<Self>, Error> {
        match byte {
            Self::UNKNOWN => Ok(None),
            byte => Self::from_half_percent(byte)
                .map(Some)
                .ok_or(Error::BadValue),
        }
    }
}

/// Rounds down to 0.5 % and stops at [`StateOfCharge::FULL`].
impl From<Fraction> for StateOfCharge {
    fn from(fraction: Fraction) -> Self {
        u8::try_from(fraction.as_hundredths_of_percent() / 50)
            .ok()
            .and_then(Self::from_half_percent)
            .unwrap_or(Self::FULL)
    }
}

impl From<StateOfCharge> for Fraction {
    fn from(charge: StateOfCharge) -> Self {
        Self::from_hundredths_of_percent(u16::from(charge.0) * 50)
    }
}

/// A battery power in 10 W, which reaches 327 kW. Positive out of the
/// battery, negative into it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Power(i16);

impl Power {
    pub const ZERO: Self = Self(0);

    pub const fn from_decawatts(decawatts: i16) -> Self {
        Self(decawatts)
    }

    pub const fn as_decawatts(self) -> i16 {
        self.0
    }
}

/// The voltage of a pack in 10 mV, at most 655.34 V.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PackVoltage(u16);

impl PackVoltage {
    /// The field of a voltage that is not known.
    const UNKNOWN: u16 = u16::MAX;
    pub const MAX: Self = Self(Self::UNKNOWN - 1);

    /// `None` above [`PackVoltage::MAX`].
    pub const fn from_centivolts(centivolts: u16) -> Option<Self> {
        if centivolts == Self::UNKNOWN {
            None
        } else {
            Some(Self(centivolts))
        }
    }

    pub const fn as_centivolts(self) -> u16 {
        self.0
    }

    pub(crate) fn encode(voltage: Option<Self>) -> [u8; 2] {
        voltage.map_or(Self::UNKNOWN, |v| v.0).to_be_bytes()
    }

    pub(crate) const fn decode(bytes: [u8; 2]) -> Option<Self> {
        Self::from_centivolts(u16::from_be_bytes(bytes))
    }
}

/// Rounds down to 10 mV and stops at [`PackVoltage::MAX`].
impl From<Millivolts> for PackVoltage {
    fn from(voltage: Millivolts) -> Self {
        u16::try_from(voltage.get() / 10)
            .ok()
            .and_then(Self::from_centivolts)
            .unwrap_or(Self::MAX)
    }
}

impl From<PackVoltage> for Millivolts {
    fn from(voltage: PackVoltage) -> Self {
        Self::new(u32::from(voltage.0) * 10)
    }
}

/// The voltage of a cell in 1 mV.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CellVoltage(u16);

impl CellVoltage {
    /// The field of a voltage that is not known.
    const UNKNOWN: u16 = u16::MAX;
    pub const MAX: Self = Self(Self::UNKNOWN - 1);

    /// `None` above [`CellVoltage::MAX`].
    pub const fn from_millivolts(millivolts: u16) -> Option<Self> {
        if millivolts == Self::UNKNOWN {
            None
        } else {
            Some(Self(millivolts))
        }
    }

    pub const fn as_millivolts(self) -> u16 {
        self.0
    }

    pub(crate) fn encode(voltage: Option<Self>) -> [u8; 2] {
        voltage.map_or(Self::UNKNOWN, |v| v.0).to_be_bytes()
    }

    pub(crate) const fn decode(bytes: [u8; 2]) -> Option<Self> {
        Self::from_millivolts(u16::from_be_bytes(bytes))
    }
}

/// Stops at [`CellVoltage::MAX`].
impl From<Millivolts> for CellVoltage {
    fn from(voltage: Millivolts) -> Self {
        u16::try_from(voltage.get())
            .ok()
            .and_then(Self::from_millivolts)
            .unwrap_or(Self::MAX)
    }
}

impl From<CellVoltage> for Millivolts {
    fn from(voltage: CellVoltage) -> Self {
        Self::new(u32::from(voltage.0))
    }
}

/// The current through the string in 0.1 A, at most 3276.7 A either way.
/// Positive out of the battery, negative into it, as [`Power`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StringCurrent(i16);

impl StringCurrent {
    pub const ZERO: Self = Self(0);
    /// The field of a current that is not known.
    const UNKNOWN: i16 = i16::MIN;

    /// `None` for `i16::MIN`, which the field uses for an unknown current.
    pub const fn from_deciamperes(deciamperes: i16) -> Option<Self> {
        if deciamperes == Self::UNKNOWN {
            None
        } else {
            Some(Self(deciamperes))
        }
    }

    pub const fn as_deciamperes(self) -> i16 {
        self.0
    }

    pub(crate) fn encode(current: Option<Self>) -> [u8; 2] {
        current.map_or(Self::UNKNOWN, |i| i.0).to_be_bytes()
    }

    pub(crate) const fn decode(bytes: [u8; 2]) -> Option<Self> {
        Self::from_deciamperes(i16::from_be_bytes(bytes))
    }
}

/// Rounds toward zero to 0.1 A and stops at the ends of the range.
impl From<Milliamperes> for StringCurrent {
    fn from(current: Milliamperes) -> Self {
        let limit = i32::from(i16::MAX);
        let deciamperes = (current.get() / 100).clamp(-limit, limit);
        Self(i16::try_from(deciamperes).unwrap_or(i16::MAX))
    }
}

impl From<StringCurrent> for Milliamperes {
    fn from(current: StringCurrent) -> Self {
        Self::new(i32::from(current.0) * 100)
    }
}

/// The most current a pack allows in one direction, in 0.1 A and at most
/// 409.5 A. The size of the current, without a direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CurrentLimit(u16);

impl CurrentLimit {
    /// No current is allowed.
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(0x0fff);

    /// `None` above [`CurrentLimit::MAX`].
    pub const fn from_deciamperes(deciamperes: u16) -> Option<Self> {
        if deciamperes <= Self::MAX.0 {
            Some(Self(deciamperes))
        } else {
            None
        }
    }

    pub const fn as_deciamperes(self) -> u16 {
        self.0
    }

    /// Two limits in three bytes, the first in the high bits.
    pub(crate) const fn encode_pair(first: Self, second: Self) -> [u8; 3] {
        let [_, a, b, c] = ((first.0 as u32) << 12 | second.0 as u32).to_be_bytes();
        [a, b, c]
    }

    pub(crate) const fn decode_pair([a, b, c]: [u8; 3]) -> (Self, Self) {
        let pair = u32::from_be_bytes([0, a, b, c]);
        let mask = Self::MAX.0 as u32;
        (Self((pair >> 12 & mask) as u16), Self((pair & mask) as u16))
    }
}

/// Rounds down to 0.1 A, so a limit never grows. A negative current gives
/// [`CurrentLimit::ZERO`] and a large one [`CurrentLimit::MAX`].
impl From<Milliamperes> for CurrentLimit {
    fn from(current: Milliamperes) -> Self {
        let deciamperes = (current.get() / 100).clamp(0, i32::from(Self::MAX.0));
        Self(u16::try_from(deciamperes).unwrap_or(0))
    }
}

impl From<CurrentLimit> for Milliamperes {
    fn from(limit: CurrentLimit) -> Self {
        Self::new(i32::from(limit.0) * 100)
    }
}

/// A temperature in whole degrees Celsius, from -127 to 127.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Celsius(i8);

impl Celsius {
    pub const ZERO: Self = Self(0);
    /// The field of a temperature that is not known.
    const UNKNOWN: i8 = i8::MIN;

    /// `None` for `i8::MIN`, which the field uses for an unknown
    /// temperature.
    pub const fn from_degrees(degrees: i8) -> Option<Self> {
        if degrees == Self::UNKNOWN {
            None
        } else {
            Some(Self(degrees))
        }
    }

    pub const fn as_degrees(self) -> i8 {
        self.0
    }

    pub(crate) fn encode(temperature: Option<Self>) -> u8 {
        temperature.map_or(Self::UNKNOWN, |t| t.0).cast_unsigned()
    }

    pub(crate) const fn decode(byte: u8) -> Option<Self> {
        Self::from_degrees(byte.cast_signed())
    }
}
