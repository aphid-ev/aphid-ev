//! CAN protocol between the ECU bootloader and the programming device.
//!
//! The specification is the wiki page at <https://bladlus.se/wiki/bootloader/>;
//! this crate is its single implementation. A bootloader cannot be updated over
//! CAN, so once the first one is in an ECU, extend the protocol compatibly and
//! never change what an existing frame means.
//!
//! Everything here is plain data and decoding. The bootloader moves [`Frame`]s
//! between this crate and its CAN peripheral, writes assembled [`Block`]s to
//! flash, and checks the application [`image`] before it starts it.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

mod block;
mod frame;
pub mod image;
mod reset;
mod timeout;

pub use block::*;
pub use frame::*;
pub use image::{EcuType, ImageError, ImageHeader, UnknownEcu, parse_version_part};
pub use reset::{POWER_ON_WINDOW_MS, ResetCause, WAKEUP_WINDOW_MS};
pub use timeout::*;

use core::fmt;

use strum::{FromRepr, VariantArray};

/// Sent by a node on startup. Carries no node ID in the identifier.
pub const WAKEUP_ID: u16 = 0x7ff;
/// Catch bootloader, `CATCH_BASE_ID + node`.
pub const CATCH_BASE_ID: u16 = 0x7f0;
/// Command response, shared by every node: `0x7ef + node` would collide with
/// the catch frames.
pub const RESPONSE_ID: u16 = 0x7ef;
/// Bootloader command, `COMMAND_BASE_ID + node`.
pub const COMMAND_BASE_ID: u16 = 0x7e0;
/// Block data, `BLOCK_DATA_BASE_ID + node`.
pub const BLOCK_DATA_BASE_ID: u16 = 0x7d0;

/// Reset request, `RESET_REQUEST_BASE_ID + node`. For the application and not
/// for the bootloader, which ignores it.
pub const RESET_REQUEST_BASE_ID: u16 = 0x7b0;

/// Not a bootloader frame: kept free for bus tests, such as `can-usb ping`
/// against a node running `can-echo`. It sits just below the bootloader's
/// identifiers, so test traffic never looks like a bootloader frame, and it
/// is not one of the OBD-II diagnostic identifiers (`0x7df`, `0x7e0` to
/// `0x7ef`).
pub const BUS_TEST_ID: u16 = 0x7cf;

/// The answer to a [`BUS_TEST_ID`] frame: `can-echo` sends the same data
/// back on this identifier.
///
/// A test node streams on [`BUS_TEST_ID`] as fast as the bus takes frames.
/// If the echo went out on the same identifier, the two nodes would start
/// frames together, tie in arbitration and then differ in the data, which
/// is a bit error for the one that loses. A different identifier settles
/// arbitration instead.
pub const BUS_TEST_ECHO_ID: u16 = 0x7ce;

/// The standard identifier `can-echo` answers a frame on `id` with:
/// [`BUS_TEST_ECHO_ID`] for [`BUS_TEST_ID`], `id` itself for everything
/// else.
pub const fn echo_id(id: u16) -> u16 {
    if id == BUS_TEST_ID {
        BUS_TEST_ECHO_ID
    } else {
        id
    }
}

/// Guards **Erase flash**, so a stray frame cannot wipe the application.
pub const ERASE_KEY: u32 = 0x1234_5678;

/// Guards **Reset request**, so a stray frame cannot reset an ECU: "BOOT".
pub const RESET_KEY: u32 = u32::from_be_bytes(*b"BOOT");

/// Payload bytes in one **Block data** frame; the first byte is the index.
pub const SUB_BLOCK_LEN: usize = 7;

/// The largest block: 256 sub-blocks, as many as a one-byte index can name.
pub const MAX_BLOCK_LEN: usize = 256 * SUB_BLOCK_LEN;

/// Block offsets are multiples of this, the flash programming granularity.
pub const PROGRAM_ALIGNMENT: u32 = 8;

/// Codes carried by an error response. The discriminants are wire values, and
/// [`Error::meaning`] describes each one.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr, VariantArray)]
pub enum Error {
    Overflow = 1,
    Checksum = 2,
    Header = 3,
    FdCan = 4,
    InvalidKey = 5,
    Alignment = 6,
    Program = 7,
    InvalidImage = 8,
    Timeout = 9,
}

impl Error {
    /// What went wrong, as the `bootloader` wiki page says it. The page has the
    /// limits that a block has to keep to.
    pub const fn meaning(self) -> &'static str {
        match self {
            Self::Overflow => {
                "Block data ran past the length in **Program block**, or the block is empty, too long or does not fit in the application region"
            }
            Self::Checksum => "The assembled block did not match the CRC in **Program block**",
            Self::Header => "The node could not build a response frame",
            Self::FdCan => "The CAN peripheral rejected a transmission",
            Self::InvalidKey => "**Erase flash** carried the wrong key",
            Self::Alignment => "The block offset is not aligned to a double word of the flash",
            Self::Program => "The flash peripheral reported an erase or programming failure",
            Self::InvalidImage => "**Start application** found no valid image",
            Self::Timeout => {
                "The block data stopped coming while the node collected a block. The block is dropped"
            }
        }
    }
}

pub type Result<T> = core::result::Result<T, Error>;

/// A node's address on the bus, 0 to 15.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeId(u8);

impl NodeId {
    /// The bus master.
    pub const MASTER: Self = Self(0);
    /// The main MCU of the VCM, which is the bus master.
    pub const VCM: Self = Self::MASTER;
    pub const FRONT_BMS: Self = Self(1);
    pub const REAR_BMS: Self = Self(2);
    pub const DISPLAY: Self = Self(3);
    /// The second MCU of the VCM.
    pub const VCM_SUPERVISOR: Self = Self(4);
    /// The programming device. It never runs a bootloader, so its catch and
    /// command identifiers may alias [`WAKEUP_ID`] and [`RESPONSE_ID`].
    pub const PROGRAMMER: Self = Self(15);

    /// `None` above 15, where the per-node identifiers would run into the
    /// next range.
    pub const fn new(id: u8) -> Option<Self> {
        if id < 16 { Some(Self(id)) } else { None }
    }

    /// The BMS with this level on PACK ID. The boards are the same, and only
    /// the wiring tells them apart: the front pack ties PACK ID to ground,
    /// and the rear pack leaves it open, so that the pin reads high.
    pub const fn from_pack_id(high: bool) -> Self {
        if high {
            Self::REAR_BMS
        } else {
            Self::FRONT_BMS
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }

    /// Who has this address, as the `bootloader` wiki page says it. `None` for
    /// an address that is free.
    pub const fn role(self) -> Option<&'static str> {
        match self {
            Self::VCM => Some("Bus master, the VCM main MCU"),
            Self::FRONT_BMS => Some("Front BMS"),
            Self::REAR_BMS => Some("Rear BMS"),
            Self::DISPLAY => Some("Display"),
            Self::VCM_SUPERVISOR => Some("VCM supervisor MCU"),
            Self::PROGRAMMER => Some("Programming device"),
            _ => None,
        }
    }

    /// The short name of the ECU at this address, for use in a sentence. `None`
    /// for an address that no ECU has.
    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::VCM => Some("VCM"),
            Self::FRONT_BMS => Some("front BMS"),
            Self::REAR_BMS => Some("rear BMS"),
            Self::DISPLAY => Some("display"),
            Self::VCM_SUPERVISOR => Some("VCM supervisor"),
            _ => None,
        }
    }
}

/// An application version, from its image header and reported in the wakeup
/// frame. A later version is the greater one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(
    feature = "postcard",
    derive(
        serde::Serialize,
        serde::Deserialize,
        postcard::experimental::max_size::MaxSize
    )
)]
pub struct SemVer {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl SemVer {
    /// What **Wakeup** reports when the node has no valid image.
    pub const NONE: Self = Self {
        major: 0,
        minor: 0,
        patch: 0,
    };

    /// Whether units with these versions work together, because no breaking
    /// change is between them. They have the same major version then, or below
    /// 1.0.0 the same minor version.
    pub const fn is_compatible_with(self, other: Self) -> bool {
        self.major == other.major && (self.major > 0 || self.minor == other.minor)
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_ecu_or_the_programmer_has_a_role() {
        for node in (0..16).filter_map(NodeId::new) {
            let in_use = node.ecu().is_some() || node == NodeId::PROGRAMMER;
            assert_eq!(node.role().is_some(), in_use, "{node:?}");
            assert_eq!(node.name().is_some(), node.ecu().is_some(), "{node:?}");
        }
    }

    const fn version(major: u8, minor: u8, patch: u8) -> SemVer {
        SemVer {
            major,
            minor,
            patch,
        }
    }

    #[test]
    fn a_major_version_works_together_and_below_one_a_minor() {
        for (one, other, compatible) in [
            (version(1, 0, 0), version(1, 9, 3), true),
            (version(1, 0, 0), version(2, 0, 0), false),
            (version(0, 9, 0), version(1, 9, 0), false),
            (version(0, 1, 0), version(0, 1, 7), true),
            (version(0, 1, 7), version(0, 2, 0), false),
        ] {
            assert_eq!(one.is_compatible_with(other), compatible, "{one} {other}");
            assert_eq!(other.is_compatible_with(one), compatible, "{other} {one}");
        }
    }

    #[test]
    fn a_later_version_is_greater() {
        let versions = [
            version(0, 1, 9),
            version(0, 1, 10),
            version(0, 2, 0),
            version(1, 0, 0),
        ];

        assert!(versions.is_sorted());
    }

    #[test]
    fn node_ids_stop_at_fifteen() {
        assert_eq!(NodeId::new(15), Some(NodeId::PROGRAMMER));
        assert_eq!(NodeId::new(16), None);
    }

    #[test]
    fn every_ecu_has_its_own_node_id() {
        let ids = [
            NodeId::VCM,
            NodeId::FRONT_BMS,
            NodeId::REAR_BMS,
            NodeId::DISPLAY,
            NodeId::VCM_SUPERVISOR,
            NodeId::PROGRAMMER,
        ];

        assert_eq!(ids.map(NodeId::get), [0, 1, 2, 3, 4, 15]);
    }

    #[test]
    fn the_front_pack_grounds_pack_id() {
        assert_eq!(NodeId::from_pack_id(false), NodeId::FRONT_BMS);
        assert_eq!(NodeId::from_pack_id(true), NodeId::REAR_BMS);
    }

    /// The identifiers of the nodes that run a bootloader must not overlap
    /// each other or the shared ones.
    #[test]
    fn identifier_ranges_do_not_overlap() {
        let ranges = [
            RESET_REQUEST_BASE_ID,
            BLOCK_DATA_BASE_ID,
            COMMAND_BASE_ID,
            CATCH_BASE_ID,
        ];
        let mut ids: Vec<u16> = ranges.iter().flat_map(|base| *base..base + 15).collect();
        ids.extend([RESPONSE_ID, WAKEUP_ID, BUS_TEST_ID, BUS_TEST_ECHO_ID]);
        let count = ids.len();

        ids.sort_unstable();
        ids.dedup();

        assert_eq!(ids.len(), count);
        assert!(ids.iter().all(|id| *id <= 0x7ff));
    }

    /// The bus test identifier must not be mistaken for a bootloader frame
    /// of any node, the programming device included.
    #[test]
    fn bus_test_identifier_is_outside_the_bootloader_range() {
        let bootloader = BLOCK_DATA_BASE_ID..=WAKEUP_ID;

        assert!(!bootloader.contains(&BUS_TEST_ID));
    }

    /// The echo is a bus test frame too, and must not tie with the frame it
    /// answers.
    #[test]
    fn bus_test_echo_identifier_is_outside_the_bootloader_range_and_its_own() {
        let bootloader = BLOCK_DATA_BASE_ID..=WAKEUP_ID;

        assert!(!bootloader.contains(&BUS_TEST_ECHO_ID));
        assert_ne!(BUS_TEST_ECHO_ID, BUS_TEST_ID);
    }

    #[test]
    fn only_the_bus_test_identifier_is_echoed_on_another() {
        assert_eq!(echo_id(BUS_TEST_ID), BUS_TEST_ECHO_ID);
        assert_eq!(echo_id(BUS_TEST_ECHO_ID), BUS_TEST_ECHO_ID);
        assert_eq!(echo_id(0x123), 0x123);
        assert_eq!(echo_id(0), 0);
        assert_eq!(echo_id(0x7ff), 0x7ff);
    }

    /// The programming device never runs a bootloader, which is what makes
    /// its own per-node identifiers safe to alias the shared ones.
    #[test]
    fn programmer_identifiers_alias_the_shared_ones() {
        let programmer = NodeId::PROGRAMMER.get() as u16;

        assert_eq!(CATCH_BASE_ID + programmer, WAKEUP_ID);
        assert_eq!(COMMAND_BASE_ID + programmer, RESPONSE_ID);
    }

    #[test]
    fn error_codes_round_trip() {
        for code in 1..=9 {
            assert_eq!(Error::from_repr(code).map(|e| e as u8), Some(code));
        }
        // 0 is the status of a command that succeeded.
        assert_eq!(Error::from_repr(0), None);
        assert_eq!(Error::from_repr(10), None);
    }

    #[test]
    fn max_block_fits_the_index() {
        assert_eq!(MAX_BLOCK_LEN / SUB_BLOCK_LEN, u8::MAX as usize + 1);
    }
}
