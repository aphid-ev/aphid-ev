//! The bytes on the bus.

use parameters::{
    Answer, Error, Frame, Info, LogWord, NodeId, ParameterId, Refusal, Request, SemVer, Value,
};

const ID: ParameterId = ParameterId::new(0x1234);

const REQUESTS: [(Request, [u8; 8]); 12] = [
    (Request::Info, [0, 0, 0, 0, 0, 0, 0, 0]),
    (Request::Read(ID), [1, 0x12, 0x34, 0, 0, 0, 0, 0]),
    (
        Request::write(ID, Value::U32(0x0102_0304)),
        [2, 0x12, 0x34, 0, 1, 2, 3, 4],
    ),
    (
        Request::write(ID, Value::I32(-2)),
        [2, 0x12, 0x34, 0, 0xff, 0xff, 0xff, 0xfe],
    ),
    (
        Request::write(ID, Value::Bool(true)),
        [2, 0x12, 0x34, 0, 0, 0, 0, 1],
    ),
    (Request::Save, [3, 0, 0, 0, 0, 0, 0, 0]),
    (Request::RestoreDefaults, [4, 0, 0, 0, 0, 0, 0, 0]),
    (Request::FirmwareVersion, [5, 0, 0, 0, 0, 0, 0, 0]),
    (Request::Measure(ID), [6, 0x12, 0x34, 0, 0, 0, 0, 0]),
    (Request::LogInfo, [7, 0, 0, 0, 0, 0, 0, 0]),
    (Request::ReadLog(WORD), [8, 4, 127, 0, 0, 0, 0, 0]),
    (Request::ClearLog, [9, 0, 0, 0, 0, 0, 0, 0]),
];

const WORD: LogWord = LogWord {
    word: 4,
    place: 127,
};

const ANSWERS: [(Answer, [u8; 8]); 12] = [
    (
        Answer::Info(Info {
            protocol_version: 1,
            unsaved_changes: true,
            fingerprint: 0xdead_beef,
        }),
        [0, 1, 1, 0, 0xde, 0xad, 0xbe, 0xef],
    ),
    (
        Answer::Info(Info {
            protocol_version: 1,
            unsaved_changes: false,
            fingerprint: 1,
        }),
        [0, 1, 0, 0, 0, 0, 0, 1],
    ),
    (
        Answer::Read { id: ID, bits: 500 },
        [1, 0x12, 0x34, 0, 0, 0, 0x01, 0xf4],
    ),
    (
        Answer::Written { id: ID, bits: 500 },
        [2, 0x12, 0x34, 0, 0, 0, 0x01, 0xf4],
    ),
    (Answer::Saved, [3, 0, 0, 0, 0, 0, 0, 0]),
    (Answer::DefaultsRestored, [4, 0, 0, 0, 0, 0, 0, 0]),
    (
        Answer::FirmwareVersion(SemVer {
            major: 1,
            minor: 4,
            patch: 2,
        }),
        [5, 0, 0, 0, 1, 4, 2, 0],
    ),
    (
        Answer::Measured { id: ID, bits: 500 },
        [6, 0x12, 0x34, 0, 0, 0, 0x01, 0xf4],
    ),
    (
        Answer::LogInfo {
            capacity: 128,
            newest: 300,
        },
        [7, 0, 128, 0, 0, 0, 0x01, 0x2c],
    ),
    (
        Answer::LogWord {
            word: WORD,
            bits: 0x0102_0304,
        },
        [8, 4, 127, 0, 1, 2, 3, 4],
    ),
    (Answer::LogCleared, [9, 0, 0, 0, 0, 0, 0, 0]),
    (
        Answer::Refused {
            command: 2,
            id: ID,
            reason: Refusal::NotInSafeState,
        },
        [2, 0x12, 0x34, 4, 0, 0, 0, 0],
    ),
];

#[test]
fn requests_have_these_bytes_both_ways() {
    for (request, data) in REQUESTS {
        let frame = Frame { id: 0x701, data };

        assert_eq!(request.to_frame(NodeId::FRONT_BMS), frame);
        assert_eq!(
            Request::from_frame(&frame),
            Ok((NodeId::FRONT_BMS, request))
        );
    }
}

#[test]
fn answers_have_these_bytes_both_ways() {
    for (answer, data) in ANSWERS {
        let frame = Frame { id: 0x713, data };

        assert_eq!(answer.to_frame(NodeId::DISPLAY), frame);
        assert_eq!(Answer::from_frame(&frame), Ok((NodeId::DISPLAY, answer)));
    }
}

#[test]
fn refusals_have_these_codes() {
    let refusals = [
        Refusal::UnknownCommand,
        Refusal::UnknownParameter,
        Refusal::OutOfBounds,
        Refusal::NotInSafeState,
        Refusal::NotStored,
        Refusal::Conflict,
        Refusal::OnlyMeasured,
        Refusal::NotMeasurable,
        Refusal::NotKnown,
    ];

    for (code, refusal) in (1..).zip(refusals) {
        assert_eq!(refusal as u8, code);
        assert_eq!(Refusal::try_from(code), Ok(refusal));
    }
    assert_eq!(Refusal::try_from(0), Err(Error::BadValue));
    assert_eq!(Refusal::try_from(10), Err(Error::BadValue));
}

#[test]
fn a_request_with_an_unknown_command_is_decoded_to_be_refused() {
    let frame = Frame {
        id: 0x700,
        data: [10, 0x12, 0x34, 0, 0, 0, 0, 0],
    };
    let request = Request::Unknown {
        command: 10,
        id: ID,
    };

    assert_eq!(Request::from_frame(&frame), Ok((NodeId::VCM, request)));
    assert_eq!(
        Answer::refuse(request, Refusal::UnknownCommand)
            .to_frame(NodeId::VCM)
            .data,
        [10, 0x12, 0x34, 1, 0, 0, 0, 0]
    );
}

#[test]
fn an_answer_with_an_unknown_command_or_status_is_an_error() {
    for (command, status) in [(10, 0), (1, 10), (1, 0xff)] {
        let frame = Frame {
            id: 0x710,
            data: [command, 0, 0, status, 0, 0, 0, 0],
        };
        assert_eq!(Answer::from_frame(&frame), Err(Error::BadValue));
    }
}

#[test]
fn only_the_sixteen_identifiers_of_each_direction_are_decoded() {
    for id in 0..=0x7ff {
        let frame = Frame { id, data: [0; 8] };

        assert_eq!(
            Request::from_frame(&frame).is_ok(),
            (0x700..=0x70f).contains(&id)
        );
        assert_eq!(
            Answer::from_frame(&frame).is_ok(),
            (0x710..=0x71f).contains(&id)
        );
    }
}

/// A driver's frame type.
#[derive(Debug)]
struct CanFrame {
    id: embedded_can::Id,
    data: Vec<u8>,
    remote: bool,
}

impl embedded_can::Frame for CanFrame {
    fn new(id: impl Into<embedded_can::Id>, data: &[u8]) -> Option<Self> {
        Some(Self {
            id: id.into(),
            data: data.to_vec(),
            remote: false,
        })
    }

    fn new_remote(id: impl Into<embedded_can::Id>, dlc: usize) -> Option<Self> {
        Some(Self {
            id: id.into(),
            data: vec![0; dlc],
            remote: true,
        })
    }

    fn is_extended(&self) -> bool {
        matches!(self.id, embedded_can::Id::Extended(_))
    }

    fn is_remote_frame(&self) -> bool {
        self.remote
    }

    fn id(&self) -> embedded_can::Id {
        self.id
    }

    fn dlc(&self) -> usize {
        self.data.len()
    }

    fn data(&self) -> &[u8] {
        &self.data
    }
}

#[test]
fn a_driver_frame_round_trips() {
    let frame = Request::Read(ID).to_frame(NodeId::VCM);
    let can: CanFrame = frame.to_can().unwrap();

    assert_eq!(Frame::from_can(&can), Ok(frame));
}

#[test]
fn a_driver_frame_of_another_kind_or_length_is_rejected() {
    use embedded_can::{ExtendedId, Frame as _, StandardId};

    let id = StandardId::new(0x700).unwrap();
    let extended = CanFrame::new(ExtendedId::new(0x700).unwrap(), &[0; 8]).unwrap();
    let remote = CanFrame::new_remote(id, 8).unwrap();
    let short = CanFrame::new(id, &[0; 7]).unwrap();

    assert_eq!(Frame::from_can(&extended), Err(Error::UnknownFrame));
    assert_eq!(Frame::from_can(&remote), Err(Error::UnknownFrame));
    assert_eq!(Frame::from_can(&short), Err(Error::BadDlc));
}
