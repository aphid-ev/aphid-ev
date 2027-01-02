//! Parameter values in the unit that is most convenient for the user, such as
//! Nm where the protocol carries mNm.

use std::fmt;

use parameters::{Parameter, Range, Value};

/// How the values of one parameter are shown and entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    unit: &'static str,
    /// The number in the protocol is this many decimals finer than the unit.
    decimals: u32,
    range: Range,
}

/// Why a text is not a value that can be sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadEntry {
    #[error("this is not a number")]
    NotANumber,
    #[error("enter on or off")]
    NotOnOrOff,
    /// Holds the limits.
    #[error("outside the limits, {0}")]
    OutsideLimits(String),
}

impl Scale {
    pub fn of(parameter: &Parameter) -> Self {
        let (unit, decimals) = match parameter.unit {
            "mNm" => ("Nm", 3),
            "mA" => ("A", 3),
            "mV" => ("V", 3),
            "mm/s²" => ("m/s²", 3),
            unit => [("0.1", 1), ("0.01", 2), ("0.001", 3)]
                .into_iter()
                .find_map(|(step, decimals)| match unit.strip_prefix(step)? {
                    "" => Some(("", decimals)),
                    rest => Some((rest.strip_prefix(' ')?, decimals)),
                })
                .unwrap_or((unit, 0)),
        };

        Self {
            unit,
            decimals,
            range: parameter.range,
        }
    }

    /// Empty for a number without a unit.
    pub fn unit(&self) -> &'static str {
        self.unit
    }

    /// `value` without its unit, such as `13.6`.
    pub fn show(&self, value: Value) -> String {
        let value = match value {
            Value::Bool(true) => return "on".into(),
            Value::Bool(false) => return "off".into(),
            Value::U32(value) => i64::from(value),
            Value::I32(value) => i64::from(value),
        };
        if self.decimals == 0 {
            return value.to_string();
        }

        let sign = if value < 0 { "-" } else { "" };
        let value = value.unsigned_abs();
        let one = 10_u64.pow(self.decimals);
        let text = format!(
            "{sign}{}.{:0width$}",
            value / one,
            value % one,
            width = self.decimals as usize
        );
        text.trim_end_matches('0').trim_end_matches('.').into()
    }

    /// Such as `0 to 200`.
    pub fn limits(&self) -> String {
        match self.range {
            Range::Bool { .. } => "on or off".into(),
            range => format!("{} to {}", self.show(range.min()), self.show(range.max())),
        }
    }

    /// The value that is nearest to what the user has entered, if it is within
    /// the limits. Takes a comma or a point before the decimals.
    pub fn parse(&self, text: &str) -> Result<Value, BadEntry> {
        let text = text.trim();
        if let Range::Bool { .. } = self.range {
            return match text.to_lowercase().as_str() {
                "on" => Ok(Value::Bool(true)),
                "off" => Ok(Value::Bool(false)),
                _ => Err(BadEntry::NotOnOrOff),
            };
        }

        let number = text
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or(BadEntry::NotANumber)?;
        let number = (number * 10_f64.powi(self.decimals.cast_signed())).round();
        // A number that is too large for the type becomes its largest one, which
        // is not taken for the number itself.
        #[expect(clippy::cast_possible_truncation, reason = "see above")]
        let whole = number as i64;
        let value = match self.range {
            Range::I32 { .. } => i32::try_from(whole).ok().map(Value::I32),
            _ => u32::try_from(whole).ok().map(Value::U32),
        };
        value
            .filter(|value| self.range.contains(*value))
            .ok_or_else(|| BadEntry::OutsideLimits(WithUnit(&self.limits(), self.unit).to_string()))
    }

    /// `value` with its unit, such as `13.6 %`.
    pub fn with_unit(&self, value: Value) -> String {
        WithUnit(&self.show(value), self.unit).to_string()
    }
}

struct WithUnit<'a>(&'a str, &'a str);

impl fmt::Display for WithUnit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self(number, "") => f.write_str(number),
            Self(number, unit) => write!(f, "{number} {unit}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::EcuTable;
    use boot_protocol::EcuType;
    use parameters::{Access, ParameterId, Persistence};

    fn scale(unit: &'static str, range: Range) -> Scale {
        Scale::of(&Parameter {
            id: ParameterId::new(1),
            name: "test",
            unit,
            range,
            access: Access::Always,
            persistence: Persistence::Saved,
        })
    }

    const UNSIGNED: Range = Range::U32 {
        default: 0,
        min: 0,
        max: 200_000,
    };
    const SIGNED: Range = Range::I32 {
        default: 0,
        min: -5000,
        max: 5000,
    };

    #[test]
    fn shows_a_value_in_the_unit_of_the_user() {
        for (unit, value, shown) in [
            ("mNm", 165_000, "165 Nm"),
            ("mNm", 165_050, "165.05 Nm"),
            ("mA", 5000, "5 A"),
            ("mm/s²", 700, "0.7 m/s²"),
            ("0.01 %", 1360, "13.6 %"),
            ("0.1 km/h", 5, "0.5 km/h"),
            ("0.001", 2060, "2.06"),
            ("ms", 1000, "1000 ms"),
            ("km", 0, "0 km"),
        ] {
            assert_eq!(scale(unit, UNSIGNED).with_unit(Value::U32(value)), shown);
        }
        let current = scale("mA", SIGNED);
        assert_eq!(current.with_unit(Value::I32(-250)), "-0.25 A");
        assert_eq!(current.limits(), "-5 to 5");
    }

    #[test]
    fn rounds_an_entry_to_what_the_protocol_can_carry() {
        let percent = scale("0.01 %", UNSIGNED);
        for (text, value) in [
            ("13.6", 1360),
            (" 13,604 ", 1360),
            ("13.606", 1361),
            ("0", 0),
            ("-0.001", 0),
            ("2000", 200_000),
        ] {
            assert_eq!(percent.parse(text), Ok(Value::U32(value)), "{text}");
        }
        assert_eq!(scale("mA", SIGNED).parse("-0.2504"), Ok(Value::I32(-250)));
    }

    #[test]
    fn refuses_what_is_no_number_or_outside_the_limits() {
        let torque = scale("mNm", UNSIGNED);
        for text in ["", "fast", "1.2.3", "nan", "inf", "5 Nm"] {
            assert_eq!(torque.parse(text), Err(BadEntry::NotANumber), "{text}");
        }
        for text in ["200.001", "-1", "1e30", "-1e30", "4294967.296"] {
            let error = torque.parse(text).unwrap_err();
            assert_eq!(
                error.to_string(),
                "outside the limits, 0 to 200 Nm",
                "{text}"
            );
        }
    }

    #[test]
    fn a_switch_is_on_or_off() {
        let switch = scale("", Range::Bool { default: false });

        assert_eq!(switch.parse("On"), Ok(Value::Bool(true)));
        assert_eq!(
            switch.parse(&switch.show(Value::Bool(false))),
            Ok(Value::Bool(false))
        );
        assert_eq!(switch.parse("1"), Err(BadEntry::NotOnOrOff));
        assert_eq!(switch.limits(), "on or off");
    }

    /// Opening the page and confirming a field must not change anything.
    #[test]
    fn every_parameter_keeps_its_value_when_it_is_entered_as_shown() {
        for parameter in EcuTable::of(EcuType::VcmMain).unwrap().parameters() {
            let scale = Scale::of(parameter);
            for value in [
                parameter.range.default(),
                parameter.range.min(),
                parameter.range.max(),
            ] {
                assert_eq!(scale.parse(&scale.show(value)), Ok(value), "{parameter:?}");
            }
        }
    }
}
