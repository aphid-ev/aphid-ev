//! The requests of the service tool and the answers of the ECUs.
//!
//! Every frame is eight bytes, with numbers big-endian:
//!
//! | Byte | Content |
//! | --- | --- |
//! | 0 | Command |
//! | 1 to 2 | [`ParameterId`] |
//! | 3 | 0 in a request, the status in an answer |
//! | 4 to 7 | Value |
//!
//! Bytes that a command does not use are sent as zero and ignored by the
//! decoder.

use crate::{NodeId, ParameterId, SemVer, Value};

/// A [`Request`], `REQUEST_BASE_ID + node`, from the service tool to a node.
pub const REQUEST_BASE_ID: u16 = 0x700;
/// An [`Answer`], `ANSWER_BASE_ID + node`, from that node.
pub const ANSWER_BASE_ID: u16 = 0x710;

/// The version that [`Info`] reports.
pub const PROTOCOL_VERSION: u8 = 1;

const INFO: u8 = 0;
const READ: u8 = 1;
const WRITE: u8 = 2;
const SAVE: u8 = 3;
const RESTORE_DEFAULTS: u8 = 4;
const FIRMWARE_VERSION: u8 = 5;
const MEASURE: u8 = 6;
const LOG_INFO: u8 = 7;
const READ_LOG: u8 = 8;
const CLEAR_LOG: u8 = 9;

const STATUS_OK: u8 = 0;

/// Why a frame could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The identifier or the kind of frame belongs to something else.
    UnknownFrame,
    /// The frame is not eight bytes long.
    BadDlc,
    /// The answer has a status or a command that this version does not know.
    BadValue,
}

/// A frame of the parameter protocol, as it is on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub id: u16,
    pub data: [u8; 8],
}

impl Frame {
    fn new(base: u16, node: NodeId, [command, status]: [u8; 2], id: u16, bits: u32) -> Self {
        let [id_high, id_low] = id.to_be_bytes();
        let [a, b, c, d] = bits.to_be_bytes();

        Self {
            id: base + u16::from(node.get()),
            data: [command, id_high, id_low, status, a, b, c, d],
        }
    }

    /// The node in the identifier, if the identifier starts at `base`.
    fn node(&self, base: u16) -> Result<NodeId, Error> {
        self.id
            .checked_sub(base)
            .and_then(|node| u8::try_from(node).ok())
            .and_then(NodeId::new)
            .ok_or(Error::UnknownFrame)
    }

    /// Builds a driver's frame type, such as embassy-stm32's. `None` only
    /// if the driver refuses the frame.
    pub fn to_can<F: embedded_can::Frame>(&self) -> Option<F> {
        F::new(embedded_can::StandardId::new(self.id)?, &self.data)
    }

    /// Takes a driver's frame. Extended and remote frames are not part of
    /// the protocol.
    pub fn from_can<F: embedded_can::Frame>(frame: &F) -> Result<Self, Error> {
        match frame.id() {
            embedded_can::Id::Standard(id) if !frame.is_remote_frame() => Ok(Self {
                id: id.as_raw(),
                data: frame.data().try_into().map_err(|_| Error::BadDlc)?,
            }),
            _ => Err(Error::UnknownFrame),
        }
    }
}

/// One word of an entry in the fault log. In the frame, the word is in byte 1
/// and the place in byte 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogWord {
    /// Which word of the entry. `can2::FaultRecord` has what each one means.
    pub word: u8,
    /// Where the entry is in the log: its number modulo the capacity in
    /// [`Answer::LogInfo`].
    pub place: u8,
}

impl From<ParameterId> for LogWord {
    fn from(id: ParameterId) -> Self {
        let [word, place] = id.get().to_be_bytes();
        Self { word, place }
    }
}

impl From<LogWord> for ParameterId {
    fn from(LogWord { word, place }: LogWord) -> Self {
        Self::new(u16::from_be_bytes([word, place]))
    }
}

/// What the service tool asks of an ECU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Info,
    Read(ParameterId),
    /// The value is still raw bits: only the table of the ECU says which
    /// type it has. [`Request::write`] makes one from a [`Value`].
    Write {
        id: ParameterId,
        bits: u32,
    },
    Save,
    RestoreDefaults,
    FirmwareVersion,
    /// Sets a parameter with [`Access::Measured`](crate::Access::Measured) to
    /// what the ECU measures now.
    Measure(ParameterId),
    /// How much the fault log holds. Only the VCM has a log, and another ECU
    /// does not know the three commands for it.
    LogInfo,
    ReadLog(LogWord),
    ClearLog,
    /// A command from a later version. The ECU answers that it does not know
    /// it.
    Unknown {
        command: u8,
        id: ParameterId,
    },
}

impl Request {
    pub const fn write(id: ParameterId, value: Value) -> Self {
        Self::Write {
            id,
            bits: value.to_bits(),
        }
    }

    /// The frame that sends this request to `node`.
    pub fn to_frame(self, node: NodeId) -> Frame {
        let (command, id, bits) = match self {
            Self::Info => (INFO, 0, 0),
            Self::Read(id) => (READ, id.get(), 0),
            Self::Write { id, bits } => (WRITE, id.get(), bits),
            Self::Save => (SAVE, 0, 0),
            Self::RestoreDefaults => (RESTORE_DEFAULTS, 0, 0),
            Self::FirmwareVersion => (FIRMWARE_VERSION, 0, 0),
            Self::Measure(id) => (MEASURE, id.get(), 0),
            Self::LogInfo => (LOG_INFO, 0, 0),
            Self::ReadLog(word) => (READ_LOG, ParameterId::from(word).get(), 0),
            Self::ClearLog => (CLEAR_LOG, 0, 0),
            Self::Unknown { command, id } => (command, id.get(), 0),
        };
        Frame::new(REQUEST_BASE_ID, node, [command, 0], id, bits)
    }

    /// The request in `frame`, and the node it is for.
    pub fn from_frame(frame: &Frame) -> Result<(NodeId, Self), Error> {
        let node = frame.node(REQUEST_BASE_ID)?;
        let [command, id_high, id_low, _, a, b, c, d] = frame.data;
        let id = ParameterId::new(u16::from_be_bytes([id_high, id_low]));

        let request = match command {
            INFO => Self::Info,
            READ => Self::Read(id),
            WRITE => Self::Write {
                id,
                bits: u32::from_be_bytes([a, b, c, d]),
            },
            SAVE => Self::Save,
            RESTORE_DEFAULTS => Self::RestoreDefaults,
            FIRMWARE_VERSION => Self::FirmwareVersion,
            MEASURE => Self::Measure(id),
            LOG_INFO => Self::LogInfo,
            READ_LOG => Self::ReadLog(id.into()),
            CLEAR_LOG => Self::ClearLog,
            command => Self::Unknown { command, id },
        };

        Ok((node, request))
    }
}

/// Why an ECU refused a request. The discriminants are wire values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    UnknownCommand = 1,
    UnknownParameter = 2,
    OutOfBounds = 3,
    NotInSafeState = 4,
    NotStored = 5,
    /// The value does not fit together with that of another parameter.
    Conflict = 6,
    /// The parameter cannot be written, only measured.
    OnlyMeasured = 7,
    /// The ECU cannot measure the parameter at all, or not now.
    NotMeasurable = 8,
    /// The ECU does not know the value of this live parameter, or the entry of
    /// the log is damaged or empty.
    NotKnown = 9,
}

impl TryFrom<u8> for Refusal {
    type Error = Error;

    fn try_from(status: u8) -> Result<Self, Error> {
        Ok(match status {
            1 => Self::UnknownCommand,
            2 => Self::UnknownParameter,
            3 => Self::OutOfBounds,
            4 => Self::NotInSafeState,
            5 => Self::NotStored,
            6 => Self::Conflict,
            7 => Self::OnlyMeasured,
            8 => Self::NotMeasurable,
            9 => Self::NotKnown,
            _ => return Err(Error::BadValue),
        })
    }
}

/// What an ECU says about itself. In the frame, byte 1 is the version, byte
/// 2 has the unsaved changes in bit 0, and bytes 4 to 7 are the fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub protocol_version: u8,
    /// A saved parameter has changed since it was loaded or saved.
    pub unsaved_changes: bool,
    /// [`Table::fingerprint`](crate::Table::fingerprint) of the ECU's table.
    pub fingerprint: u32,
}

/// What an ECU answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Info(Info),
    /// The value in use, as bits for
    /// [`Range::value_from_bits`](crate::Range::value_from_bits).
    Read {
        id: ParameterId,
        bits: u32,
    },
    /// The value now in use.
    Written {
        id: ParameterId,
        bits: u32,
    },
    Saved,
    DefaultsRestored,
    /// Major, minor and patch in bytes 4 to 6. It does not depend on the
    /// table, so an app with any table can read it.
    FirmwareVersion(SemVer),
    /// The value that was measured, which is now in use.
    Measured {
        id: ParameterId,
        bits: u32,
    },
    /// In the frame, `capacity` is in bytes 1 to 2. Entry `newest` is the last
    /// one, and the entries before it follow down to 1, at most `capacity` of
    /// them. 0 is an empty log.
    LogInfo {
        capacity: u16,
        newest: u32,
    },
    LogWord {
        word: LogWord,
        bits: u32,
    },
    LogCleared,
    /// The request changed nothing. `command` and `id` are those of the
    /// request.
    Refused {
        command: u8,
        id: ParameterId,
        reason: Refusal,
    },
}

impl Answer {
    /// Refuses `request`.
    pub fn refuse(request: Request, reason: Refusal) -> Self {
        let none = ParameterId::new(0);
        let (command, id) = match request {
            Request::Info => (INFO, none),
            Request::Read(id) => (READ, id),
            Request::Write { id, .. } => (WRITE, id),
            Request::Save => (SAVE, none),
            Request::RestoreDefaults => (RESTORE_DEFAULTS, none),
            Request::FirmwareVersion => (FIRMWARE_VERSION, none),
            Request::Measure(id) => (MEASURE, id),
            Request::LogInfo => (LOG_INFO, none),
            Request::ReadLog(word) => (READ_LOG, word.into()),
            Request::ClearLog => (CLEAR_LOG, none),
            Request::Unknown { command, id } => (command, id),
        };
        Self::Refused {
            command,
            id,
            reason,
        }
    }

    /// The frame that sends this answer from `node`.
    pub fn to_frame(self, node: NodeId) -> Frame {
        let (command, status, id, bits) = match self {
            Self::Info(info) => (
                INFO,
                STATUS_OK,
                u16::from_be_bytes([info.protocol_version, info.unsaved_changes.into()]),
                info.fingerprint,
            ),
            Self::Read { id, bits } => (READ, STATUS_OK, id.get(), bits),
            Self::Written { id, bits } => (WRITE, STATUS_OK, id.get(), bits),
            Self::Saved => (SAVE, STATUS_OK, 0, 0),
            Self::DefaultsRestored => (RESTORE_DEFAULTS, STATUS_OK, 0, 0),
            Self::FirmwareVersion(version) => (
                FIRMWARE_VERSION,
                STATUS_OK,
                0,
                u32::from_be_bytes([version.major, version.minor, version.patch, 0]),
            ),
            Self::Measured { id, bits } => (MEASURE, STATUS_OK, id.get(), bits),
            Self::LogInfo { capacity, newest } => (LOG_INFO, STATUS_OK, capacity, newest),
            Self::LogWord { word, bits } => {
                (READ_LOG, STATUS_OK, ParameterId::from(word).get(), bits)
            }
            Self::LogCleared => (CLEAR_LOG, STATUS_OK, 0, 0),
            Self::Refused {
                command,
                id,
                reason,
            } => (command, reason as u8, id.get(), 0),
        };
        Frame::new(ANSWER_BASE_ID, node, [command, status], id, bits)
    }

    /// The answer in `frame`, and the node that sent it.
    pub fn from_frame(frame: &Frame) -> Result<(NodeId, Self), Error> {
        let node = frame.node(ANSWER_BASE_ID)?;
        let [command, id_high, id_low, status, a, b, c, d] = frame.data;
        let id = ParameterId::new(u16::from_be_bytes([id_high, id_low]));
        let bits = u32::from_be_bytes([a, b, c, d]);

        let answer = match (status, command) {
            (STATUS_OK, INFO) => Self::Info(Info {
                protocol_version: id_high,
                unsaved_changes: id_low & 1 != 0,
                fingerprint: bits,
            }),
            (STATUS_OK, READ) => Self::Read { id, bits },
            (STATUS_OK, WRITE) => Self::Written { id, bits },
            (STATUS_OK, SAVE) => Self::Saved,
            (STATUS_OK, RESTORE_DEFAULTS) => Self::DefaultsRestored,
            (STATUS_OK, FIRMWARE_VERSION) => Self::FirmwareVersion(SemVer {
                major: a,
                minor: b,
                patch: c,
            }),
            (STATUS_OK, MEASURE) => Self::Measured { id, bits },
            (STATUS_OK, LOG_INFO) => Self::LogInfo {
                capacity: id.get(),
                newest: bits,
            },
            (STATUS_OK, READ_LOG) => Self::LogWord {
                word: id.into(),
                bits,
            },
            (STATUS_OK, CLEAR_LOG) => Self::LogCleared,
            (STATUS_OK, _) => return Err(Error::BadValue),
            (status, command) => Self::Refused {
                command,
                id,
                reason: Refusal::try_from(status)?,
            },
        };

        Ok((node, answer))
    }
}
