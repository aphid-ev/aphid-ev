//! The tables of the `bootloader` page.

use boot_protocol::image::NO_ECU;
use boot_protocol::{
    Command, EcuType, Error, Frame, ImageError, NodeId, SUB_BLOCK_LEN, SemVer, SubBlock,
};
use strum::VariantArray;

use crate::table::Table;

/// A frame of the protocol. Its identifier and lengths come from what the crate
/// encodes.
struct FrameKind {
    name: &'static str,
    sender: &'static str,
    /// The frames of this kind to or from a node, one of every length.
    examples: fn(NodeId) -> Vec<Frame>,
}

const FRAMES: [FrameKind; 6] = [
    FrameKind {
        name: "Wakeup",
        sender: "Node",
        examples: |node| vec![Frame::wakeup(node, &Ok(SemVer::NONE))],
    },
    FrameKind {
        name: "Catch bootloader",
        sender: "Programming device",
        examples: |node| vec![Frame::catch(node)],
    },
    FrameKind {
        name: "Command response",
        sender: "Node",
        examples: |_| vec![Frame::response(Ok(()))],
    },
    FrameKind {
        name: "Bootloader command",
        sender: "Programming device",
        examples: |node| {
            let program = Command::Program {
                offset: 0,
                len: 0,
                crc: 0,
            };
            [Command::Start, Command::Erase, program]
                .map(|command| Frame::command(node, &command))
                .into()
        },
    },
    FrameKind {
        name: "Block data",
        sender: "Programming device",
        examples: |node| {
            (1..=SUB_BLOCK_LEN)
                .filter_map(|len| SubBlock::new(0, &[0; SUB_BLOCK_LEN][..len]))
                .map(|sub_block| Frame::block_data(node, &sub_block))
                .collect()
        },
    },
    FrameKind {
        name: "Reset request",
        sender: "Programming device",
        examples: |node| vec![Frame::reset_request(node)],
    },
];

impl FrameKind {
    /// Such as `0x7ef`, or `0x7f0` + node when each node has its own.
    fn identifier(&self) -> String {
        let id = |node| (self.examples)(node)[0].id();
        let base = id(NodeId::MASTER);
        if id(NodeId::FRONT_BMS) == base {
            format!("`{base:#05x}`")
        } else {
            format!("`{base:#05x}` + node")
        }
    }

    /// Such as "0, 4 or 8", or "2 to 8" for more than three in a row.
    fn lengths(&self) -> String {
        let lengths: Vec<_> = (self.examples)(NodeId::MASTER)
            .iter()
            .map(|frame| frame.data().len())
            .collect();
        let in_a_row = lengths.windows(2).all(|pair| pair[0] + 1 == pair[1]);

        match lengths.as_slice() {
            [first, _, _, .., last] if in_a_row => format!("{first} to {last}"),
            [only] => only.to_string(),
            [start @ .., last] => {
                let start: Vec<_> = start.iter().map(usize::to_string).collect();
                format!("{} or {last}", start.join(", "))
            }
            [] => String::new(),
        }
    }
}

pub fn frames() -> Table<4> {
    Table {
        header: ["Identifier", "Frame", "Sent by", "DLC"],
        rows: FRAMES
            .iter()
            .map(|frame| {
                [
                    frame.identifier(),
                    frame.name.into(),
                    frame.sender.into(),
                    frame.lengths(),
                ]
            })
            .collect(),
    }
}

/// The status byte of a **Command response**.
pub fn errors() -> Table<3> {
    let success = ["0", "Success", "The node carried out the command"].map(String::from);
    let errors = Error::VARIANTS.iter().map(|&error| {
        [
            (error as u8).to_string(),
            format!("{error:?}"),
            error.meaning().into(),
        ]
    });
    Table {
        header: ["Status", "Name", "Meaning"],
        rows: [success].into_iter().chain(errors).collect(),
    }
}

/// The image status in a **Wakeup**.
pub fn image_status() -> Table<3> {
    let valid = [
        "0",
        "Valid",
        "The image passed the check, and the node starts it after the wait",
    ]
    .map(String::from);
    let errors = ImageError::VARIANTS.iter().map(|&error| {
        [
            (error as u8).to_string(),
            format!("{error:?}"),
            error.meaning().into(),
        ]
    });
    Table {
        header: ["Status", "Name", "Meaning"],
        rows: [valid].into_iter().chain(errors).collect(),
    }
}

fn nodes() -> impl Iterator<Item = NodeId> {
    (0..).map_while(NodeId::new)
}

/// The ECU types in the image header.
pub fn ecu_types() -> Table<3> {
    let types = EcuType::VARIANTS.iter().map(|&ecu| {
        let ids: Vec<_> = nodes()
            .filter(|node| node.ecu() == Some(ecu))
            .map(|node| node.get().to_string())
            .collect();
        [
            (ecu as u8).to_string(),
            ecu.name().into(),
            ids.join(" and "),
        ]
    });
    let not_given = [format!("`{NO_ECU:#x}`"), "Not given".into(), "Any".into()];
    Table {
        header: ["ECU type", "ECU", "Node IDs"],
        rows: types.chain([not_given]).collect(),
    }
}

/// The addresses that are in use.
pub fn node_ids() -> Table<2> {
    Table {
        header: ["Node ID", "Role"],
        rows: nodes()
            .filter_map(|node| Some([node.get().to_string(), node.role()?.into()]))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frames_have_their_identifiers_and_lengths() {
        let rows = frames().rows;
        let facts: Vec<_> = rows.iter().map(|[id, _, _, dlc]| [&id[..], dlc]).collect();
        assert_eq!(
            facts,
            [
                ["`0x7ff`", "5"],
                ["`0x7f0` + node", "0"],
                ["`0x7ef`", "1"],
                ["`0x7e0` + node", "0, 4 or 8"],
                ["`0x7d0` + node", "2 to 8"],
                ["`0x7b0` + node", "4"],
            ]
        );
    }

    #[test]
    fn an_ecu_type_has_all_of_its_nodes() {
        let rows = ecu_types().rows;
        assert_eq!(rows[2], ["3", "BMS", "1 and 2"]);
        assert_eq!(rows[4], ["`0xff`", "Not given", "Any"]);
    }
}
