//! What the frames on Aphid-CAN say, in words: the messages of the ECUs, the
//! parameter protocol and the bootloader protocol.

use std::fmt;
use std::time::Duration;

use aphid_can::{AliveCounter, Kind, Message};
use boot_protocol::{
    BLOCK_DATA_BASE_ID, BUS_TEST_ECHO_ID, BUS_TEST_ID, CATCH_BASE_ID, COMMAND_BASE_ID, Command,
    Frame, ImageError, NodeId, RESET_REQUEST_BASE_ID, RESPONSE_ID, SemVer, SubBlock, WAKEUP_ID,
};
use can_usb_protocol::FrameId;
use parameters::{ANSWER_BASE_ID, Answer, Parameter, ParameterId, REQUEST_BASE_ID, Request};

use crate::scale::Scale;
use crate::table::EcuTable;

/// What an identifier stands for. This is known also for a frame whose content
/// is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Message(Kind),
    ParameterRequest(NodeId),
    ParameterAnswer(NodeId),
    ResetRequest(NodeId),
    Catch(NodeId),
    BootCommand(NodeId),
    BlockData(NodeId),
    /// The identifier does not say which node answers.
    BootResponse,
    /// The node is in the data.
    Wakeup,
    BusTest,
    BusTestEcho,
    Unknown,
}

impl From<FrameId> for Topic {
    fn from(id: FrameId) -> Self {
        let FrameId::Standard(id) = id else {
            return Self::Unknown;
        };
        if let Ok(kind) = Kind::try_from(id) {
            return Self::Message(kind);
        }

        let of_node = match id {
            // These have the place of node 15 in the ranges below.
            WAKEUP_ID => return Self::Wakeup,
            RESPONSE_ID => return Self::BootResponse,
            BUS_TEST_ID => return Self::BusTest,
            BUS_TEST_ECHO_ID => return Self::BusTestEcho,
            id => match id & !0x0f {
                REQUEST_BASE_ID => Self::ParameterRequest,
                ANSWER_BASE_ID => Self::ParameterAnswer,
                RESET_REQUEST_BASE_ID => Self::ResetRequest,
                CATCH_BASE_ID => Self::Catch,
                COMMAND_BASE_ID => Self::BootCommand,
                BLOCK_DATA_BASE_ID => Self::BlockData,
                _ => return Self::Unknown,
            },
        };
        NodeId::new((id & 0x0f) as u8).map_or(Self::Unknown, of_node)
    }
}

impl Topic {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Message(kind) => kind.name(),
            Self::ParameterRequest(_) => "Parameter request",
            Self::ParameterAnswer(_) => "Parameter answer",
            Self::ResetRequest(_) => "Reset request",
            Self::Catch(_) => "Bootloader catch",
            Self::BootCommand(_) => "Bootloader command",
            Self::BlockData(_) => "Bootloader block data",
            Self::BootResponse => "Bootloader response",
            Self::Wakeup => "Bootloader wakeup",
            Self::BusTest => "Bus test",
            Self::BusTestEcho => "Bus test echo",
            Self::Unknown => "Unknown",
        }
    }

    pub const fn sender(self) -> Sender {
        match self {
            Self::Message(kind) => Sender::Ecu(kind.sender()),
            Self::ParameterAnswer(node) => Sender::Ecu(node),
            Self::ParameterRequest(_)
            | Self::ResetRequest(_)
            | Self::Catch(_)
            | Self::BootCommand(_)
            | Self::BlockData(_) => Sender::ServiceTool,
            Self::BootResponse | Self::Wakeup => Sender::Bootloader,
            Self::BusTest | Self::BusTestEcho | Self::Unknown => Sender::Unknown,
        }
    }

    /// How often an ECU sends it. It is missing when it stops. `None` for what is
    /// not sent all the time.
    pub const fn period(self) -> Option<Duration> {
        match self {
            Self::Message(kind) => Some(Duration::from_millis(kind.period_ms() as u64)),
            _ => None,
        }
    }

    /// Whether it is only sent when the service tool does something, so that a
    /// rate says nothing.
    pub const fn is_on_request(self) -> bool {
        !matches!(
            self,
            Self::Message(_) | Self::BusTest | Self::BusTestEcho | Self::Unknown
        )
    }

    /// The content of a frame with the identifier `id`, which this topic is from.
    pub fn decode(self, id: FrameId, data: &[u8]) -> Result<Content, Problem> {
        let FrameId::Standard(id) = id else {
            return Ok(Content::Bytes);
        };
        let boot = || Frame::new(id, data).ok_or(Problem::NotUnderstood);
        let parameters = || match data.try_into() {
            Ok(data) => Ok(parameters::Frame { id, data }),
            Err(_) => Err(Problem::NotUnderstood),
        };
        let content = match self {
            Self::Message(_) => {
                let (message, counter) = Message::decode(id, data)?;
                Some(Content::Message(message, counter))
            }
            Self::ParameterRequest(_) => Request::from_frame(&parameters()?)
                .ok()
                .map(|(node, request)| Content::Request(node, request)),
            Self::ParameterAnswer(_) => Answer::from_frame(&parameters()?)
                .ok()
                .map(|(node, answer)| Content::Answer(node, answer)),
            Self::ResetRequest(_) => boot()?.as_reset_request().map(Content::ResetRequest),
            Self::Catch(node) => boot()?.is_catch(node).then_some(Content::Catch(node)),
            Self::BootCommand(node) => boot()?
                .as_command(node)
                .and_then(Result::ok)
                .map(|command| Content::Command(node, command)),
            Self::BlockData(node) => boot()?
                .as_block_data(node)
                .map(|block| Content::BlockData(node, block)),
            Self::BootResponse => boot()?.as_response().map(Content::Response),
            Self::Wakeup => boot()?
                .as_wakeup()
                .map(|(node, image)| Content::Wakeup(node, image)),
            Self::BusTest | Self::BusTestEcho | Self::Unknown => Some(Content::Bytes),
        };

        content.ok_or(Problem::NotUnderstood)
    }
}

/// Who sends a frame. `Display` is for use in a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    Ecu(NodeId),
    /// This manager or another program on a CAN interface.
    ServiceTool,
    /// That of an ECU which the identifier does not tell.
    Bootloader,
    Unknown,
}

impl fmt::Display for Sender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ecu(node) => f.write_str(&name_of(*node)),
            Self::ServiceTool => f.write_str("service tool"),
            Self::Bootloader => f.write_str("bootloader"),
            Self::Unknown => f.write_str("unknown"),
        }
    }
}

fn name_of(node: NodeId) -> String {
    node.name()
        .map_or_else(|| format!("node {}", node.get()), Into::into)
}

/// What is wrong with a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    WrongChecksum,
    /// It has the alive counter of the frame before it, so its sender may send
    /// old values.
    RepeatedCounter,
    /// The length or a value is not one that this version knows.
    NotUnderstood,
}

impl Problem {
    /// Such as `2 frames with a wrong checksum`.
    pub fn counted(self, frames: u64) -> String {
        let what = match self {
            Self::WrongChecksum => "with a wrong checksum",
            Self::RepeatedCounter => "with a repeated counter",
            Self::NotUnderstood => "not understood",
        };
        let noun = if frames == 1 { "frame" } else { "frames" };
        format!("{frames} {noun} {what}")
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongChecksum => "wrong checksum",
            Self::RepeatedCounter => "repeated counter",
            Self::NotUnderstood => "not understood",
        })
    }
}

impl From<aphid_can::Error> for Problem {
    fn from(error: aphid_can::Error) -> Self {
        match error {
            aphid_can::Error::BadCrc => Self::WrongChecksum,
            aphid_can::Error::BadDlc
            | aphid_can::Error::BadValue
            | aphid_can::Error::UnknownFrame => Self::NotUnderstood,
        }
    }
}

/// The content of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Message(Message, AliveCounter),
    Request(NodeId, Request),
    Answer(NodeId, Answer),
    ResetRequest(NodeId),
    Catch(NodeId),
    Command(NodeId, Command),
    BlockData(NodeId, SubBlock),
    Response(boot_protocol::Result<()>),
    Wakeup(NodeId, Result<SemVer, ImageError>),
    /// Only the bytes, whose meaning the manager does not know.
    Bytes,
}

/// A value of a frame, for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    /// What the value means, in whole sentences. Only for the messages of the
    /// ECUs, and empty for the others.
    pub description: &'static str,
    /// `None` when the sender does not know it.
    pub value: Option<String>,
    /// Empty for what has no unit.
    pub unit: &'static str,
}

impl Field {
    fn new(name: &'static str, value: impl ToString) -> Self {
        Self {
            name,
            description: "",
            value: Some(value.to_string()),
            unit: "",
        }
    }

    /// What a frame of the service tool is for.
    fn to(node: NodeId) -> Self {
        Self::new("To", name_of(node))
    }

    /// The number of the parameter, and its name if the manager knows it.
    fn parameter(node: NodeId, id: ParameterId) -> Self {
        let id_and_name = match Self::known(node, id) {
            Some(parameter) => format!("{}, {}", id.get(), parameter.name),
            None => id.get().to_string(),
        };
        Self::new("Parameter", id_and_name)
    }

    /// The value of the parameter `id`. The table of the manager gives the unit.
    fn value(node: NodeId, id: ParameterId, bits: u32) -> Self {
        Self::known(node, id)
            .and_then(|parameter| {
                let value = parameter.range.value_from_bits(bits)?;
                let scale = Scale::of(parameter);
                Some(Self {
                    unit: scale.unit(),
                    ..Self::new("Value", scale.show(value))
                })
            })
            .unwrap_or_else(|| Self::raw(bits))
    }

    fn raw(bits: u32) -> Self {
        Self::new("Value", format_args!("{bits:#010x}"))
    }

    fn known(node: NodeId, id: ParameterId) -> Option<&'static Parameter> {
        EcuTable::of(node.ecu()?)?.get(id)
    }
}

impl From<aphid_can::Field> for Field {
    fn from(field: aphid_can::Field) -> Self {
        let is_known = field.reading != aphid_can::Reading::Unknown;
        Self {
            name: field.text.name,
            description: field.text.description,
            value: is_known.then(|| field.reading.to_string()),
            unit: field.reading.unit(),
        }
    }
}

/// The name, the value and the unit, such as `Current: 12.3 A`.
impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.value.as_deref().unwrap_or("Unknown");
        write!(f, "{}: {value}", self.name)?;
        if !self.unit.is_empty() {
            write!(f, " {}", self.unit)?;
        }
        Ok(())
    }
}

impl Content {
    /// In the order to show them in. Empty for [`Content::Bytes`].
    pub fn fields(&self) -> Vec<Field> {
        match self {
            Self::Message(message, _) => message.fields().map(Into::into).collect(),
            Self::Request(node, request) => Self::request(*node, *request),
            Self::Answer(node, answer) => Self::answer(*node, *answer),
            Self::ResetRequest(node) | Self::Catch(node) => vec![Field::to(*node)],
            Self::Command(node, command) => {
                let mut fields = vec![Field::to(*node)];
                match command {
                    Command::Start => fields.push(Field::new("Command", "start the application")),
                    Command::Erase => fields.push(Field::new("Command", "erase the flash")),
                    Command::Program { offset, len, .. } => fields.extend([
                        Field::new("Command", "program a block"),
                        Field::new("Offset", format_args!("{offset:#x}")),
                        Field {
                            unit: "bytes",
                            ..Field::new("Length", len)
                        },
                    ]),
                }
                fields
            }
            Self::BlockData(node, block) => {
                vec![Field::to(*node), Field::new("Part", block.index)]
            }
            Self::Response(Ok(())) => vec![Field::new("Result", "done")],
            Self::Response(Err(error)) => {
                // The text is from a wiki page, with the commands in bold.
                vec![Field::new("Error", error.meaning().replace("**", ""))]
            }
            Self::Wakeup(node, image) => {
                let image = match image {
                    Ok(version) => Field::new("Application", version),
                    Err(error) => Field::new("No valid application", error.meaning()),
                };
                vec![Field::new("From", name_of(*node)), image]
            }
            Self::Bytes => Vec::new(),
        }
    }

    fn request(node: NodeId, request: Request) -> Vec<Field> {
        let mut fields = vec![Field::to(node)];
        fields.extend(Self::command(node, request));
        match request {
            Request::Write { id, bits } => fields.push(Field::value(node, id, bits)),
            Request::ReadLog(word) => fields.extend([
                Field::new("Place", word.place),
                Field::new("Word", word.word),
            ]),
            _ => {}
        }
        fields
    }

    /// What a request asks for, and the parameter that it is about.
    fn command(node: NodeId, request: Request) -> Vec<Field> {
        let (command, id) = match request {
            Request::Info => ("tell about the table", None),
            Request::Read(id) => ("read", Some(id)),
            Request::Write { id, .. } => ("write", Some(id)),
            Request::Save => ("save", None),
            Request::RestoreDefaults => ("restore the defaults", None),
            Request::FirmwareVersion => ("tell the firmware version", None),
            Request::Measure(id) => ("measure", Some(id)),
            Request::LogInfo => ("tell about the fault log", None),
            Request::ReadLog(_) => ("read the fault log", None),
            Request::ClearLog => ("clear the fault log", None),
            Request::Unknown { command, .. } => {
                return vec![Field::new("Command", format_args!("unknown, {command}"))];
            }
        };

        let mut fields = vec![Field::new("Command", command)];
        fields.extend(id.map(|id| Field::parameter(node, id)));
        fields
    }

    fn answer(node: NodeId, answer: Answer) -> Vec<Field> {
        let of_parameter =
            |id, bits| vec![Field::parameter(node, id), Field::value(node, id, bits)];
        let (kind, mut fields) = match answer {
            Answer::Info(info) => (
                "about the table",
                vec![
                    Field::new("Protocol version", info.protocol_version),
                    Field::new(
                        "Unsaved changes",
                        if info.unsaved_changes { "yes" } else { "no" },
                    ),
                    Field::new("Fingerprint", format_args!("{:08x}", info.fingerprint)),
                ],
            ),
            Answer::Read { id, bits } => ("read", of_parameter(id, bits)),
            Answer::Written { id, bits } => ("written", of_parameter(id, bits)),
            Answer::Saved => ("saved", vec![]),
            Answer::DefaultsRestored => ("defaults restored", vec![]),
            Answer::FirmwareVersion(version) => {
                ("firmware version", vec![Field::new("Version", version)])
            }
            Answer::Measured { id, bits } => ("measured", of_parameter(id, bits)),
            Answer::LogInfo { capacity, newest } => (
                "about the fault log",
                vec![
                    Field::new("Places", capacity),
                    Field::new("Newest entry", newest),
                ],
            ),
            Answer::LogWord { word, bits } => (
                "fault log",
                vec![
                    Field::new("Place", word.place),
                    Field::new("Word", word.word),
                    Field::raw(bits),
                ],
            ),
            Answer::LogCleared => ("fault log cleared", vec![]),
            Answer::Refused {
                command,
                id,
                reason,
            } => {
                let [high, low] = id.get().to_be_bytes();
                let asked = Request::from_frame(&parameters::Frame {
                    id: REQUEST_BASE_ID + u16::from(node.get()),
                    data: [command, high, low, 0, 0, 0, 0, 0],
                });
                let mut fields = vec![Field::new("Reason", reason)];
                fields.extend(
                    asked
                        .into_iter()
                        .flat_map(|(node, request)| Self::command(node, request)),
                );
                ("refused", fields)
            }
        };
        fields.insert(0, Field::new("Answer", kind));
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::{Bms, BmsMeasurements, StringCurrent};
    use boot_protocol::MAX_BLOCK_LEN;
    use parameters::{Info, LogWord, Refusal, Value};
    use vcm_control::settings::TABLE;

    /// The name, the sender and the fields of a frame, as one text each.
    fn read(id: u16, data: &[u8]) -> (&'static str, String, Vec<String>) {
        let id = FrameId::Standard(id);
        let topic = Topic::from(id);
        let content = topic.decode(id, data).unwrap();
        (
            topic.name(),
            topic.sender().to_string(),
            content.fields().iter().map(Field::to_string).collect(),
        )
    }

    fn fields(frame: &Frame) -> Vec<String> {
        read(frame.id(), frame.data()).2
    }

    fn request(node: NodeId, request: Request) -> Vec<String> {
        let frame = request.to_frame(node);
        let (name, sender, fields) = read(frame.id, &frame.data);
        assert_eq!(
            (name, sender.as_str()),
            ("Parameter request", "service tool")
        );
        fields
    }

    fn answer(node: NodeId, answer: Answer) -> Vec<String> {
        let frame = answer.to_frame(node);
        let (name, sender, fields) = read(frame.id, &frame.data);
        assert_eq!((name, sender), ("Parameter answer", name_of(node)));
        fields
    }

    #[test]
    fn a_message_has_its_sender_and_its_values() {
        let measurements = BmsMeasurements {
            current: StringCurrent::from_deciamperes(-123),
            ..BmsMeasurements::default()
        };
        let message = Message::BmsMeasurements(Bms::Rear, measurements);

        let (name, sender, fields) = read(message.id(), &message.encode(AliveCounter::new(3)));

        assert_eq!((name, sender.as_str()), ("BMS measurements", "rear BMS"));
        assert_eq!(
            fields,
            [
                "Stack voltage: Unknown",
                "Output voltage: Unknown",
                "Current: -12.3 A"
            ]
        );
    }

    #[test]
    fn a_parameter_has_its_name_and_its_unit() {
        let parameter = TABLE
            .parameters()
            .iter()
            .find(|parameter| parameter.unit == "mNm")
            .unwrap();
        let name = format!("Parameter: {}, {}", parameter.id.get(), parameter.name);
        let id = parameter.id;

        assert_eq!(
            request(NodeId::VCM, Request::write(id, Value::U32(84_500))),
            ["To: VCM", "Command: write", &name, "Value: 84.5 Nm"]
        );
        assert_eq!(
            answer(NodeId::VCM, Answer::Read { id, bits: 2_000 }),
            ["Answer: read", &name, "Value: 2 Nm"]
        );
    }

    #[test]
    fn a_parameter_that_the_manager_does_not_know_has_its_number() {
        let id = ParameterId::new(0x1234);

        assert_eq!(
            answer(NodeId::DISPLAY, Answer::Read { id, bits: 255 }),
            ["Answer: read", "Parameter: 4660", "Value: 0x000000ff"]
        );
    }

    #[test]
    fn a_refusal_says_what_was_asked_and_why_not() {
        let id = ParameterId::new(0x1234);
        let refused = Answer::refuse(Request::Write { id, bits: 7 }, Refusal::NotInSafeState);

        assert_eq!(
            answer(NodeId::FRONT_BMS, refused),
            [
                "Answer: refused",
                "Reason: the ECU is not in its safe state",
                "Command: write",
                "Parameter: 4660"
            ]
        );
    }

    #[test]
    fn the_other_parameter_frames_say_what_they_are_for() {
        let word = LogWord { word: 1, place: 9 };
        assert_eq!(
            request(NodeId::VCM, Request::ReadLog(word)),
            [
                "To: VCM",
                "Command: read the fault log",
                "Place: 9",
                "Word: 1"
            ]
        );
        let info = Info {
            protocol_version: 1,
            unsaved_changes: true,
            fingerprint: 0xab,
        };
        assert_eq!(
            answer(NodeId::VCM, Answer::Info(info)),
            [
                "Answer: about the table",
                "Protocol version: 1",
                "Unsaved changes: yes",
                "Fingerprint: 000000ab"
            ]
        );
        assert_eq!(
            request(
                NodeId::VCM,
                Request::Unknown {
                    command: 99,
                    id: ParameterId::new(0)
                }
            ),
            ["To: VCM", "Command: unknown, 99"]
        );
    }

    #[test]
    fn a_frame_of_the_bootloader_has_its_node_and_command() {
        let node = NodeId::REAR_BMS;
        let version = SemVer {
            major: 1,
            minor: 2,
            patch: 3,
        };
        let program = Command::Program {
            offset: 0x700,
            len: u16::try_from(MAX_BLOCK_LEN).unwrap(),
            crc: 0,
        };
        for (frame, name, sender, expected) in [
            (
                Frame::reset_request(node),
                "Reset request",
                "service tool",
                vec!["To: rear BMS"],
            ),
            (
                Frame::catch(node),
                "Bootloader catch",
                "service tool",
                vec!["To: rear BMS"],
            ),
            (
                Frame::command(node, &Command::Erase),
                "Bootloader command",
                "service tool",
                vec!["To: rear BMS", "Command: erase the flash"],
            ),
            (
                Frame::command(node, &program),
                "Bootloader command",
                "service tool",
                vec![
                    "To: rear BMS",
                    "Command: program a block",
                    "Offset: 0x700",
                    "Length: 1792 bytes",
                ],
            ),
            (
                Frame::block_data(node, &SubBlock::new(5, &[1, 2]).unwrap()),
                "Bootloader block data",
                "service tool",
                vec!["To: rear BMS", "Part: 5"],
            ),
            (
                Frame::response(Ok(())),
                "Bootloader response",
                "bootloader",
                vec!["Result: done"],
            ),
            (
                Frame::wakeup(node, &Ok(version)),
                "Bootloader wakeup",
                "bootloader",
                vec!["From: rear BMS", "Application: 1.2.3"],
            ),
        ] {
            let found = read(frame.id(), frame.data());
            let expected = expected.into_iter().map(String::from).collect();
            assert_eq!(found, (name, sender.into(), expected));
        }

        let error = fields(&Frame::response(Err(boot_protocol::Error::InvalidKey)));
        assert_eq!(error, ["Error: Erase flash carried the wrong key"]);
        let broken = fields(&Frame::wakeup(node, &Err(ImageError::Missing)));
        assert!(
            broken[1].starts_with("No valid application: "),
            "{broken:?}"
        );
    }

    #[test]
    fn a_frame_that_does_not_fit_its_identifier_is_not_understood() {
        for (id, data) in [
            (0x100, &[0; 7][..]),
            (0x700, &[0; 3]),
            (0x711, &[99, 0, 0, 0, 0, 0, 0, 0]),
            (0x7b1, b"BOOM"),
            (0x7e1, &[0; 4]),
            (0x7ef, &[0xee]),
            (0x7f1, &[0]),
            (0x7ff, &[]),
        ] {
            let id = FrameId::Standard(id);
            assert_eq!(
                Topic::from(id).decode(id, data),
                Err(Problem::NotUnderstood),
                "{id:?}"
            );
        }
    }

    #[test]
    fn an_extended_identifier_is_never_a_message_of_the_car() {
        for id in [0x100, 0x711, 0x7ff] {
            assert_eq!(Topic::from(FrameId::Extended(id)), Topic::Unknown);
            assert_ne!(Topic::from(FrameId::Standard(id as u16)), Topic::Unknown);
        }
        assert_eq!(Topic::from(FrameId::Standard(0x7a0)), Topic::Unknown);
        assert_eq!(Topic::from(FrameId::Standard(0x7cf)), Topic::BusTest);
    }
}
