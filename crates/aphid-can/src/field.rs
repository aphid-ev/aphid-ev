//! The content of a message as names and values for a person, for the manager and
//! the wiki. The firmware does not use this.

use core::fmt;

use ecu_core::{Distance, Fraction, Millivolts, Power, Speed};

use crate::{CellVoltage, Celsius, CurrentLimit, PackVoltage, StateOfCharge, StringCurrent};

/// A field of a message: what it means and how it is sent.
#[derive(Debug, Clone, Copy)]
pub struct FieldText {
    pub name: &'static str,
    /// What the value means, in whole sentences.
    pub description: &'static str,
    pub bits: Bits,
    pub format: Format,
}

/// The value of a field in one message.
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub text: FieldText,
    pub reading: Reading,
}

/// A [`FieldText`], and how to take the value out of the message.
pub(crate) struct Entry<T: 'static> {
    pub name: &'static str,
    pub description: &'static str,
    pub bits: Bits,
    pub format: Format,
    pub reading: fn(&T) -> Reading,
}

impl<T> Entry<T> {
    pub(crate) fn text(&self) -> FieldText {
        FieldText {
            name: self.name,
            description: self.description,
            bits: self.bits,
            format: self.format,
        }
    }

    pub(crate) fn of(&self, content: &T) -> Field {
        Field {
            text: self.text(),
            reading: (self.reading)(content),
        }
    }
}

/// Where a field is in the frame. Bytes count from 0, and the lowest bit of a byte
/// is 0. In a field that covers a part of several bytes, the bits count in the
/// big-endian number that the bytes make together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bits {
    byte: u8,
    bytes: u8,
    high: u8,
    low: u8,
}

impl Bits {
    /// All of `count` bytes.
    pub(crate) const fn bytes(first: u8, count: u8) -> Self {
        Self::of_bytes(first, count, 8 * count - 1, 0)
    }

    /// The bits from `high` down to `low` of `count` bytes.
    pub(crate) const fn of_bytes(first: u8, count: u8, high: u8, low: u8) -> Self {
        assert!(first + count <= 6 && high < 8 * count && low <= high);
        Self {
            byte: first,
            bytes: count,
            high,
            low,
        }
    }

    /// The bits from `high` down to `low` of one byte.
    pub(crate) const fn within(byte: u8, high: u8, low: u8) -> Self {
        Self::of_bytes(byte, 1, high, low)
    }

    pub(crate) const fn bit(byte: u8, bit: u8) -> Self {
        Self::of_bytes(byte, 1, bit, bit)
    }

    /// `content` with `number` in this place.
    #[cfg(test)]
    pub(crate) fn put(self, content: [u8; 6], number: u32) -> [u8; 6] {
        let shift = 8 * (6 - self.byte - self.bytes) + self.low;
        let mask = ((1 << self.count()) - 1) << shift;
        let [_, _, bytes @ ..] =
            (Self::number(content) & !mask | u64::from(number) << shift).to_be_bytes();
        bytes
    }

    /// Whether `bit` of the whole content, from the last one, is in this place.
    #[cfg(test)]
    pub(crate) fn has(self, bit: u8) -> bool {
        let ones = self.put([0; 6], u32::MAX >> (32 - self.count()));
        Self::number(ones) >> bit & 1 != 0
    }

    #[cfg(test)]
    fn number([a, b, c, d, e, f]: [u8; 6]) -> u64 {
        u64::from_be_bytes([0, 0, a, b, c, d, e, f])
    }

    /// The place of its highest bit, counted from the start of the frame.
    pub const fn start(self) -> u8 {
        8 * (self.byte + self.bytes) - 1 - self.high
    }

    /// The first and the last byte that it has bits in.
    pub const fn byte_range(self) -> (u8, u8) {
        (self.byte, self.byte + self.bytes - 1)
    }

    /// The highest and the lowest bit.
    pub const fn bit_range(self) -> (u8, u8) {
        (self.high, self.low)
    }

    /// The number of bits.
    pub const fn count(self) -> u8 {
        self.high - self.low + 1
    }
}

/// What the bits of a field stand for.
#[derive(Debug, Clone, Copy)]
pub enum Format {
    /// One bit, with the words for 0 and 1.
    Flag([&'static str; 2]),
    /// The name of each code. `None` for a code that is not used.
    Codes(fn(u8) -> Option<&'static str>),
    Number {
        /// What one bit is worth, with its unit.
        step: &'static str,
        /// In two's complement.
        is_signed: bool,
        /// The numbers that stand for something else.
        special: &'static [(u32, &'static str)],
    },
    /// Codes that have a table of their own.
    Text(&'static str),
}

impl Format {
    /// The codes of `T`, with their names.
    pub(crate) const fn codes<T: Named + TryFrom<u8>>() -> Self {
        Self::Codes(|code| T::try_from(code).ok().map(T::name))
    }

    pub(crate) const CLOSED: Self = Self::Flag(["Open", "Closed"]);
    /// For a switch to ground at a pin with a pull-up.
    pub(crate) const CLOSED_WHEN_LOW: Self = Self::Flag(["Closed", "Open"]);
    pub(crate) const ON: Self = Self::Flag(["Off", "On"]);
    pub(crate) const YES: Self = Self::Flag(["No", "Yes"]);

    pub(crate) const fn number(
        step: &'static str,
        special: &'static [(u32, &'static str)],
    ) -> Self {
        Self::Number {
            step,
            is_signed: false,
            special,
        }
    }

    pub(crate) const fn signed(
        step: &'static str,
        special: &'static [(u32, &'static str)],
    ) -> Self {
        Self::Number {
            step,
            is_signed: true,
            special,
        }
    }
}

/// A value in the unit that a person uses, with the resolution of its field.
/// `Display` leaves out the unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Number {
        /// This many decimals finer than the unit.
        number: i64,
        decimals: u8,
        unit: &'static str,
    },
    Text(&'static str),
    /// The sender does not know the value.
    Unknown,
}

impl Reading {
    /// For what the message does not have now, such as the reason of a block that
    /// there is not.
    pub(crate) const NONE: Self = Self::Text("None");

    pub(crate) fn number(number: impl Into<i64>, decimals: u8, unit: &'static str) -> Self {
        Self::Number {
            number: number.into(),
            decimals,
            unit,
        }
    }

    /// For a contactor or a switch.
    pub(crate) const fn closed(is_closed: bool) -> Self {
        Self::Text(if is_closed { "Closed" } else { "Open" })
    }

    pub(crate) const fn on(is_on: bool) -> Self {
        Self::Text(if is_on { "On" } else { "Off" })
    }

    pub(crate) const fn yes(is_so: bool) -> Self {
        Self::Text(if is_so { "Yes" } else { "No" })
    }

    /// Empty for what has no unit.
    pub const fn unit(&self) -> &'static str {
        match self {
            Self::Number { unit, .. } => unit,
            Self::Text(_) | Self::Unknown => "",
        }
    }
}

impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Number {
                number, decimals, ..
            } => {
                let sign = if number < 0 { "-" } else { "" };
                let number = number.unsigned_abs();
                let one = 10_u64.pow(decimals.into());
                write!(f, "{sign}{}", number / one)?;
                if decimals > 0 {
                    let width = decimals.into();
                    write!(f, ".{:0width$}", number % one)?;
                }
                Ok(())
            }
            Self::Text(text) => f.write_str(text),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// `None` is a value that the sender does not know.
/// A value that is shown as a word, such as a state. It becomes a [`Reading`]
/// with `into()`, like a voltage does.
pub trait Named {
    fn name(self) -> &'static str;
}

impl<T: Named> From<T> for Reading {
    fn from(value: T) -> Self {
        Self::Text(value.name())
    }
}

impl<T: Into<Self>> From<Option<T>> for Reading {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Unknown, Into::into)
    }
}

impl From<StateOfCharge> for Reading {
    fn from(charge: StateOfCharge) -> Self {
        Self::number(i64::from(charge.as_half_percent()) * 5, 1, "%")
    }
}

impl From<Fraction> for Reading {
    fn from(fraction: Fraction) -> Self {
        Self::number(fraction.as_hundredths_of_percent(), 2, "%")
    }
}

impl From<PackVoltage> for Reading {
    fn from(voltage: PackVoltage) -> Self {
        Self::number(voltage.as_centivolts(), 2, "V")
    }
}

impl From<CellVoltage> for Reading {
    fn from(voltage: CellVoltage) -> Self {
        Self::number(voltage.as_millivolts(), 3, "V")
    }
}

impl From<Millivolts> for Reading {
    fn from(voltage: Millivolts) -> Self {
        Self::number(voltage.get(), 3, "V")
    }
}

impl From<StringCurrent> for Reading {
    fn from(current: StringCurrent) -> Self {
        Self::number(current.as_deciamperes(), 1, "A")
    }
}

impl From<CurrentLimit> for Reading {
    fn from(limit: CurrentLimit) -> Self {
        Self::number(limit.as_deciamperes(), 1, "A")
    }
}

impl From<Celsius> for Reading {
    fn from(temperature: Celsius) -> Self {
        Self::number(temperature.as_degrees(), 0, "°C")
    }
}

impl From<Speed> for Reading {
    fn from(speed: Speed) -> Self {
        Self::number(speed.as_deci_kmh(), 1, "km/h")
    }
}

impl From<Power> for Reading {
    fn from(power: Power) -> Self {
        Self::number(power.as_decawatts(), 2, "kW")
    }
}

impl From<Distance> for Reading {
    fn from(distance: Distance) -> Self {
        Self::number(distance.as_metres(), 3, "km")
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::string::ToString as _;

    #[test]
    fn a_number_keeps_its_sign_and_its_zeros() {
        for (number, decimals, text) in [
            (0, 0, "0"),
            (-7, 0, "-7"),
            (-5, 1, "-0.5"),
            (1_204, 2, "12.04"),
            (3_600, 3, "3.600"),
        ] {
            assert_eq!(Reading::number(number, decimals, "V").to_string(), text);
        }
    }

    #[test]
    fn each_quantity_is_in_the_unit_of_a_person() {
        for (reading, text, unit) in [
            (Reading::from(StateOfCharge::FULL), "100.0", "%"),
            (Fraction::ONE.into(), "100.00", "%"),
            (PackVoltage::from_centivolts(18_720).into(), "187.20", "V"),
            (CellVoltage::from_millivolts(3_652).into(), "3.652", "V"),
            (Millivolts::new(12_400).into(), "12.400", "V"),
            (StringCurrent::from_deciamperes(-123).into(), "-12.3", "A"),
            (CurrentLimit::MAX.into(), "409.5", "A"),
            (Celsius::from_degrees(-4).into(), "-4", "°C"),
            (Speed::from_deci_kmh(624).into(), "62.4", "km/h"),
            (Power::from_decawatts(-330).into(), "-3.30", "kW"),
            (Distance::from_metres(1_234_567).into(), "1234.567", "km"),
            (None::<Celsius>.into(), "Unknown", ""),
        ] {
            assert_eq!((reading.to_string().as_str(), reading.unit()), (text, unit));
        }
    }

    #[test]
    fn a_field_has_its_place_in_the_frame() {
        for (bits, bytes, range, count, start) in [
            (Bits::bytes(4, 1), (4, 4), (7, 0), 8, 32),
            (Bits::bytes(0, 2), (0, 1), (15, 0), 16, 0),
            (Bits::within(5, 7, 4), (5, 5), (7, 4), 4, 40),
            (Bits::bit(0, 7), (0, 0), (7, 7), 1, 0),
            (Bits::of_bytes(1, 2, 11, 0), (1, 2), (11, 0), 12, 12),
        ] {
            assert_eq!((bits.byte_range(), bits.bit_range()), (bytes, range));
            assert_eq!((bits.count(), bits.start()), (count, start));
        }
    }
}
