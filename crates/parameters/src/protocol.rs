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

use core::fmt;

use strum::FromRepr;

use crate::{NodeId, ParameterId, SemVer, Value};

/// A [`Request`], `REQUEST_BASE_ID + node`, from the service tool to a node.
pub const REQUEST_BASE_ID: u16 = 0x700;
/// An [`Answer`], `ANSWER_BASE_ID + node`, from that node.
pub const ANSWER_BASE_ID: u16 = 0x710;

/// The version that [`Info`] reports.
pub const PROTOCOL_VERSION: u8 = 1;

/// Byte 0 of a frame. A code keeps its meaning for good. It is not in the
/// public types, because an ECU also answers a command that it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
#[repr(u8)]
enum Command {
    Info = 0,
    Read = 1,
    Write = 2,
    Save = 3,
    RestoreDefaults = 4,
    FirmwareVersion = 5,
    Measure = 6,
    LogInfo = 7,
    ReadLog = 8,
    ClearLog = 9,
}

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
    /// Which word of the entry. `aphid_can::FaultRecord` has what each one means.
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

    /// The bytes 0 to 2 of the frame: the command, and the ID or what is in its
    /// place.
    fn head(self) -> (u8, ParameterId) {
        let none = ParameterId::new(0);
        let (command, id) = match self {
            Self::Info => (Command::Info, none),
            Self::Read(id) => (Command::Read, id),
            Self::Write { id, .. } => (Command::Write, id),
            Self::Save => (Command::Save, none),
            Self::RestoreDefaults => (Command::RestoreDefaults, none),
            Self::FirmwareVersion => (Command::FirmwareVersion, none),
            Self::Measure(id) => (Command::Measure, id),
            Self::LogInfo => (Command::LogInfo, none),
            Self::ReadLog(word) => (Command::ReadLog, word.into()),
            Self::ClearLog => (Command::ClearLog, none),
            Self::Unknown { command, id } => return (command, id),
        };
        (command as u8, id)
    }

    /// The frame that sends this request to `node`.
    pub fn to_frame(self, node: NodeId) -> Frame {
        let (command, id) = self.head();
        let bits = match self {
            Self::Write { bits, .. } => bits,
            _ => 0,
        };
        Frame::new(REQUEST_BASE_ID, node, [command, 0], id.get(), bits)
    }

    /// The request in `frame`, and the node it is for.
    pub fn from_frame(frame: &Frame) -> Result<(NodeId, Self), Error> {
        let node = frame.node(REQUEST_BASE_ID)?;
        let [command, id_high, id_low, _, a, b, c, d] = frame.data;
        let id = ParameterId::new(u16::from_be_bytes([id_high, id_low]));

        let Some(command) = Command::from_repr(command) else {
            return Ok((node, Self::Unknown { command, id }));
        };
        let request = match command {
            Command::Info => Self::Info,
            Command::Read => Self::Read(id),
            Command::Write => Self::Write {
                id,
                bits: u32::from_be_bytes([a, b, c, d]),
            },
            Command::Save => Self::Save,
            Command::RestoreDefaults => Self::RestoreDefaults,
            Command::FirmwareVersion => Self::FirmwareVersion,
            Command::Measure => Self::Measure(id),
            Command::LogInfo => Self::LogInfo,
            Command::ReadLog => Self::ReadLog(id.into()),
            Command::ClearLog => Self::ClearLog,
        };

        Ok((node, request))
    }
}

/// Why an ECU refused a request. The discriminants are wire values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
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
        Self::from_repr(status).ok_or(Error::BadValue)
    }
}

/// The reason in words, for the user of the service tool.
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownCommand => "the firmware does not know this command",
            Self::UnknownParameter => "the firmware does not have this parameter",
            Self::OutOfBounds => "the value is outside the limits",
            Self::NotInSafeState => "the ECU is not in its safe state",
            Self::NotStored => "the ECU could not store it",
            Self::Conflict => "the value does not fit together with another parameter",
            Self::OnlyMeasured => "the parameter can only be measured",
            Self::NotMeasurable => "the ECU cannot measure this, or not now",
            Self::NotKnown => "the ECU does not know the value",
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
        let (command, id) = request.head();
        Self::Refused {
            command,
            id,
            reason,
        }
    }

    /// The frame that sends this answer from `node`.
    pub fn to_frame(self, node: NodeId) -> Frame {
        let (command, id, bits) = match self {
            Self::Info(info) => (
                Command::Info,
                u16::from_be_bytes([info.protocol_version, info.unsaved_changes.into()]),
                info.fingerprint,
            ),
            Self::Read { id, bits } => (Command::Read, id.get(), bits),
            Self::Written { id, bits } => (Command::Write, id.get(), bits),
            Self::Saved => (Command::Save, 0, 0),
            Self::DefaultsRestored => (Command::RestoreDefaults, 0, 0),
            Self::FirmwareVersion(version) => (
                Command::FirmwareVersion,
                0,
                u32::from_be_bytes([version.major, version.minor, version.patch, 0]),
            ),
            Self::Measured { id, bits } => (Command::Measure, id.get(), bits),
            Self::LogInfo { capacity, newest } => (Command::LogInfo, capacity, newest),
            Self::LogWord { word, bits } => (Command::ReadLog, ParameterId::from(word).get(), bits),
            Self::LogCleared => (Command::ClearLog, 0, 0),
            Self::Refused {
                command,
                id,
                reason,
            } => {
                let head = [command, reason as u8];
                return Frame::new(ANSWER_BASE_ID, node, head, id.get(), 0);
            }
        };
        Frame::new(ANSWER_BASE_ID, node, [command as u8, STATUS_OK], id, bits)
    }

    /// The answer in `frame`, and the node that sent it.
    pub fn from_frame(frame: &Frame) -> Result<(NodeId, Self), Error> {
        let node = frame.node(ANSWER_BASE_ID)?;
        let [command, id_high, id_low, status, a, b, c, d] = frame.data;
        let id = ParameterId::new(u16::from_be_bytes([id_high, id_low]));
        let bits = u32::from_be_bytes([a, b, c, d]);

        if status != STATUS_OK {
            let reason = Refusal::try_from(status)?;
            let refused = Self::Refused {
                command,
                id,
                reason,
            };
            return Ok((node, refused));
        }
        let command = Command::from_repr(command).ok_or(Error::BadValue)?;
        let answer = match command {
            Command::Info => Self::Info(Info {
                protocol_version: id_high,
                unsaved_changes: id_low & 1 != 0,
                fingerprint: bits,
            }),
            Command::Read => Self::Read { id, bits },
            Command::Write => Self::Written { id, bits },
            Command::Save => Self::Saved,
            Command::RestoreDefaults => Self::DefaultsRestored,
            Command::FirmwareVersion => Self::FirmwareVersion(SemVer {
                major: a,
                minor: b,
                patch: c,
            }),
            Command::Measure => Self::Measured { id, bits },
            Command::LogInfo => Self::LogInfo {
                capacity: id.get(),
                newest: bits,
            },
            Command::ReadLog => Self::LogWord {
                word: id.into(),
                bits,
            },
            Command::ClearLog => Self::LogCleared,
        };

        Ok((node, answer))
    }
}
