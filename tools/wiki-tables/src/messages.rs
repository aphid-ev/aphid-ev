//! The tables of the messages on the `aphid-can` page.

use std::fmt::Write as _;

use aphid_can::{BlockReason, Bms, Format, Kind, OpenReason, ReasonText, TripReason};
use strum::VariantArray;

use crate::table::Table;

/// Every message, in the order of the identifiers. Those of a BMS are there once,
/// with the front one as the sender.
fn kinds() -> impl Iterator<Item = Kind> {
    (0..=0x7ff)
        .filter_map(|id| Kind::try_from(id).ok())
        .filter(|kind| kind.sender() != Bms::Rear.node())
}

fn is_from_bms(kind: Kind) -> bool {
    kind.sender() == Bms::Front.node()
}

fn identifier(kind: Kind) -> String {
    match is_from_bms(kind) {
        true => format!("`{:#05x}` + node", kind.id() & !0x0f),
        false => format!("`{:#05x}`", kind.id()),
    }
}

/// One line for each message.
pub fn overview() -> Table<4> {
    Table {
        header: ["Identifier", "Message", "Sender", "Period"],
        rows: kinds()
            .map(|kind| {
                let sender = if is_from_bms(kind) { "Each BMS" } else { "VCM" };
                [
                    identifier(kind),
                    format!("[{}](#{})", kind.name(), anchor(kind)),
                    sender.into(),
                    format!("{} ms", kind.period_ms()),
                ]
            })
            .collect(),
    }
}

/// The part of the heading after the `#`.
fn anchor(kind: Kind) -> String {
    format!(
        "message-{:x}",
        kind.id() & if is_from_bms(kind) { !0x0f } else { !0 }
    )
}

/// A heading and a table for each message, in the order of the bits.
pub fn layouts() -> String {
    let mut text = String::new();
    for kind in kinds() {
        let mut fields: Vec<_> = kind.fields().collect();
        fields.sort_by_key(|field| field.bits.start());
        let table = Table {
            header: ["Byte", "Bit", "Field", "Format", "Meaning"],
            rows: fields
                .into_iter()
                .map(|field| {
                    [
                        range(field.bits.byte_range()),
                        range(field.bits.bit_range()),
                        field.name.into(),
                        format(field.format, field.bits.count()),
                        field.description.into(),
                    ]
                })
                .collect(),
        };
        writeln!(text, "## {} {{#{}}}\n\n{table}", kind.name(), anchor(kind))
            .expect("a string takes everything");
    }
    text
}

/// Keeps what belongs together on one line of a cell.
const NO_BREAK: char = '\u{a0}';

/// Such as `7`, or `15 to 4`.
fn range((from, to): (u8, u8)) -> String {
    match from == to {
        true => from.to_string(),
        false => format!("{from}{NO_BREAK}to{NO_BREAK}{to}"),
    }
}

fn format(format: Format, bits: u8) -> String {
    let codes = |codes: &mut dyn Iterator<Item = (u32, &str)>| {
        let codes: Vec<_> = codes
            .map(|(code, name)| format!("`{code}`{NO_BREAK}{name}"))
            .collect();
        codes.join(", ")
    };
    match format {
        Format::Flag(words) => codes(&mut (0..).zip(words)),
        Format::Codes(name) => codes(
            &mut (0..1_u32 << bits)
                .filter_map(|code| Some((code, name(u8::try_from(code).ok()?)?))),
        ),
        Format::Number {
            step,
            is_signed,
            special,
        } => {
            let mut text = match step {
                "1" => "Number".to_owned(),
                step => format!("{step} per bit"),
            };
            if is_signed {
                text += ", signed";
            }
            for (number, word) in special {
                write!(text, ", `{number:#x}`{NO_BREAK}{word}").expect("a string takes everything");
            }
            text
        }
        Format::Text(text) => text.into(),
    }
}

/// The reasons of a BMS.
fn reasons<T: Copy + 'static>(
    all: &'static [T],
    code: fn(T) -> u8,
    text: fn(T) -> ReasonText,
) -> Table<3> {
    Table {
        header: ["Code", "Reason", "What the BMS has seen"],
        rows: all
            .iter()
            .map(|&reason| {
                let ReasonText { name, description } = text(reason);
                [code(reason).to_string(), name.into(), description.into()]
            })
            .collect(),
    }
}

pub fn block_reasons() -> Table<3> {
    reasons(
        BlockReason::VARIANTS,
        |reason| reason as u8,
        BlockReason::text,
    )
}

pub fn open_reasons() -> Table<3> {
    reasons(
        OpenReason::VARIANTS,
        |reason| reason as u8,
        OpenReason::text,
    )
}

pub fn trip_reasons() -> Table<3> {
    reasons(
        TripReason::VARIANTS,
        |reason| reason as u8,
        TripReason::text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_of_both_bms_has_one_row() {
        let rows = overview().rows;

        assert_eq!(rows.len(), 15);
        let status = [
            "`0x110` + node",
            "[BMS status](#message-110)",
            "Each BMS",
            "10 ms",
        ];
        assert_eq!(rows[1], status);
        assert_eq!(rows[14][0], "`0x635`");
    }

    #[test]
    fn a_layout_has_the_place_and_the_format_of_each_field() {
        let text = layouts().replace(NO_BREAK, " ");

        for line in [
            "## VCM motion {#message-631}",
            "| 0 to 1 | 15 to 0 | Motor speed | 1 rpm per bit, signed, `0x8000` Unknown | ",
            "| 5 | 3 to 2 | Direction | `0` Neutral, `1` Drive, `2` Reverse | ",
            "| 0 | 7 | Front negative | `0` Open, `1` Closed | ",
        ] {
            assert!(text.lines().any(|found| found.starts_with(line)), "{line}");
        }
    }
}
