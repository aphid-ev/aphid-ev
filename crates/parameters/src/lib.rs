//! Parameters: values that can be changed without new firmware.
//!
//! The specification is the wiki page at <https://bladlus.se/wiki/parameters/>;
//! this crate is its single implementation. It has no parameters of its own.
//! Each ECU's crate declares a [`Table`], and the firmware and the manager
//! app are built from the same one.
//!
//! - [`Request`] and [`Answer`] are the protocol on Aphid-CAN.
//! - [`Server`] is the ECU's side of it. It checks every write against the
//!   ECU's own table.
//! - [`Store`] keeps the values in a byte-addressed memory, such as an FRAM.
//! - [`RecordStore`] does the same for a value that is not a parameter, such as
//!   an odometer.
//!
//! At start the ECU loads its values and gives them to the server:
//!
//! ```
//! # use embedded_storage::Storage;
//! use parameters::{
//!     Access, Loaded, Parameter, ParameterId, Persistence, Range, SemVer, Server, Store,
//!     Table,
//! };
//!
//! const CREEP: ParameterId = ParameterId::new(1);
//!
//! static TABLE: Table<1> = Table::new([Parameter {
//!     id: CREEP,
//!     name: "Creep torque",
//!     unit: "0.01 %",
//!     range: Range::U32 { default: 500, min: 0, max: 2_000 },
//!     access: Access::SafeState,
//!     persistence: Persistence::Saved,
//! }]);
//!
//! /// Two copies of 512 bytes from address 0.
//! const STORE: Store<512> = Store::new(0);
//!
//! fn start(fram: &mut impl Storage, version: SemVer) -> Server<1> {
//!     let (values, loaded) = STORE.load(fram, &TABLE);
//!     if !matches!(loaded, Loaded::Saved { .. } | Loaded::Blank) {
//!         // Raise a fault.
//!     }
//!     Server::new(values, version)
//! }
//! ```

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]
// This runs beside the step functions, which must not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod parameter;
mod protocol;
mod record;
mod server;
mod store;
mod table;

pub use boot_protocol::{NodeId, SemVer};
pub use parameter::{Access, Parameter, ParameterId, Persistence, Range, Value};
pub use protocol::{
    ANSWER_BASE_ID, Answer, Error, Frame, Info, LogWord, PROTOCOL_VERSION, REQUEST_BASE_ID,
    Refusal, Request,
};
pub use record::{Record, RecordStore};
pub use server::{Action, EcuState, LiveWrite, Measurement, NotLive, Server};
pub use store::{Loaded, Store, StoreError};
pub use table::{Table, Values};

/// The CRC-32 of zlib and Ethernet, for the fingerprint and the stored
/// copies.
const CRC: crc::Crc<u32, crc::NoTable> = crc::Crc::<u32, crc::NoTable>::new(&crc::CRC_32_ISO_HDLC);
