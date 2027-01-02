//! Core of the manager: everything its window and its command line do on the
//! bus, without drawing or printing. It also has a simulated car, for
//! the tests and for trying the manager without hardware.

pub mod backup;
pub mod bus;
pub mod car_update;
pub mod client;
pub mod compatibility;
pub mod firmware;
pub mod messages;
pub mod monitor;
pub mod recording;
pub mod replay;
pub mod scale;
pub mod scan;
pub mod session;
pub mod simulation;
pub mod table;
pub mod topic;
pub mod update;
pub mod usb;

use boot_protocol::SemVer;

/// The version of the manager, to compare the ECUs with. The parameter tables
/// and the messages that it knows are those of this version.
pub const VERSION: SemVer = {
    const fn number(text: &str) -> u8 {
        match u8::from_str_radix(text, 10) {
            Ok(number) => number,
            Err(_) => panic!("a part of the version does not fit in a byte"),
        }
    }

    SemVer {
        major: number(env!("CARGO_PKG_VERSION_MAJOR")),
        minor: number(env!("CARGO_PKG_VERSION_MINOR")),
        patch: number(env!("CARGO_PKG_VERSION_PATCH")),
    }
};
