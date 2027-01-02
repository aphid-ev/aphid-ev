extern crate std;

use super::*;
use ecu_core::{Distance, Fraction, MillinewtonMetres, Power, Speed};
use std::format;
use std::string::{String, ToString as _};
use std::vec::Vec;

const STATUS: VehicleStatus = VehicleStatus {
    speed: Speed::from_deci_kmh(513),
    state_of_charge: StateOfCharge::from_half_percent(153),
    state: VehicleState::Ready,
    direction: Direction::Drive,
};

/// The frame for `content` with a valid CRC, to test the checks after it.
pub(crate) fn sealed(id: u16, content: [u8; 7]) -> [u8; 8] {
    let [a, b, c, d, e, f, g] = content;
    let mut data = [a, b, c, d, e, f, g, 0];
    data[7] = Message::checksum(id, &data);
    data
}

#[test]
fn the_crc_is_crc_8_autosar() {
    assert_eq!(CRC.checksum(b"123456789"), 0xdf);
}

/// The CRC bytes here come from a separate implementation in Python.
#[test]
fn vehicle_status_has_these_bytes() {
    let message = Message::VehicleStatus(STATUS);

    assert_eq!(message.id(), 0x600);
    assert_eq!(
        message.encode(AliveCounter::new(10)),
        [0x02, 0x01, 0x00, 0x00, 0x99, 0x14, 0x0a, 0x2e]
    );
}

#[test]
fn trip_status_has_these_bytes() {
    let message = Message::TripStatus(TripStatus {
        power: Power::from_decawatts(-330),
        odometer: Some(Distance::from_metres(123_456_789)),
    });

    assert_eq!(message.id(), 0x610);
    assert_eq!(
        message.encode(AliveCounter::new(3)),
        [0xfe, 0xb6, 0x07, 0x5b, 0xcd, 0x15, 0x03, 0x49]
    );
}

#[test]
fn vehicle_status_round_trips() {
    for state in [
        VehicleState::Standby,
        VehicleState::Ready,
        VehicleState::Charging,
        VehicleState::Fault,
    ] {
        for direction in [Direction::Neutral, Direction::Drive, Direction::Reverse] {
            for state_of_charge in [None, Some(StateOfCharge::EMPTY), Some(StateOfCharge::FULL)] {
                let message = Message::VehicleStatus(VehicleStatus {
                    speed: Speed::from_deci_kmh(u16::MAX),
                    state_of_charge,
                    state,
                    direction,
                });
                let counter = AliveCounter::new(15);

                assert_eq!(
                    Message::decode(message.id(), &message.encode(counter)),
                    Ok((message, counter))
                );
            }
        }
    }
}

#[test]
fn trip_status_round_trips() {
    for (decawatts, metres) in [
        (i16::MIN, None),
        (-330, Some(0)),
        (0, Some(1)),
        (8_000, Some(99_999_999)),
        (i16::MAX, Some(u32::MAX - 1)),
    ] {
        let message = Message::TripStatus(TripStatus {
            power: Power::from_decawatts(decawatts),
            odometer: metres.map(Distance::from_metres),
        });
        let counter = AliveCounter::default();

        assert_eq!(
            Message::decode(message.id(), &message.encode(counter)),
            Ok((message, counter))
        );
    }
}

#[test]
fn every_flipped_bit_is_rejected() {
    let data = Message::VehicleStatus(STATUS).encode(AliveCounter::new(5));

    for bit in 0..64 {
        let mut flipped = data;
        flipped[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(
            Message::decode(VEHICLE_STATUS_ID, &flipped),
            Err(Error::BadCrc)
        );
    }
}

#[test]
fn a_frame_does_not_pass_as_another_message() {
    let data = Message::VehicleStatus(STATUS).encode(AliveCounter::default());

    assert_eq!(Message::decode(TRIP_STATUS_ID, &data), Err(Error::BadCrc));
}

#[test]
fn a_wrong_length_is_rejected() {
    let data = Message::VehicleStatus(STATUS).encode(AliveCounter::default());

    assert_eq!(Message::decode(VEHICLE_STATUS_ID, &[]), Err(Error::BadDlc));
    assert_eq!(
        Message::decode(VEHICLE_STATUS_ID, &data[..7]),
        Err(Error::BadDlc)
    );
}

#[test]
fn unknown_values_are_rejected() {
    // The state of charge above 100 %, state 4 and direction 3.
    for content in [
        [0, 0, 0, 0, 201, 0, 0],
        [0, 0, 0, 0, 0xfe, 0, 0],
        [0, 0, 0, 0, 0, 0x40, 0],
        [0, 0, 0, 0, 0, 0x0c, 0],
    ] {
        assert_eq!(
            Message::decode(VEHICLE_STATUS_ID, &sealed(VEHICLE_STATUS_ID, content)),
            Err(Error::BadValue)
        );
    }
}

#[test]
fn reserved_bits_are_ignored() {
    let data = sealed(VEHICLE_STATUS_ID, [0, 0, 1, 2, 0xff, 0x03, 0xf0]);
    assert_eq!(
        Message::decode(VEHICLE_STATUS_ID, &data),
        Ok((
            Message::VehicleStatus(VehicleStatus::default()),
            AliveCounter::default()
        ))
    );
}

#[test]
fn another_identifier_is_unknown() {
    let known = every_message().map(|message| message.id());

    for id in 0..=0x7ff {
        let unknown = Message::decode(id, &[0; 8]) == Err(Error::UnknownFrame);
        assert_eq!(unknown, !known.contains(&id), "{id:#x}");
    }
}

#[test]
fn a_state_of_charge_converts_to_a_fraction_and_back() {
    for half_percent in 0..=200 {
        let charge = StateOfCharge::from_half_percent(half_percent).unwrap();
        assert_eq!(StateOfCharge::from(Fraction::from(charge)), charge);
    }
    assert_eq!(Fraction::from(StateOfCharge::EMPTY), Fraction::ZERO);
    assert_eq!(Fraction::from(StateOfCharge::FULL), Fraction::ONE);
}

#[test]
fn a_fraction_rounds_down_to_a_state_of_charge_and_stops_at_full() {
    for (hundredths, half_percent) in [(49, 0), (50, 1), (7_699, 153), (9_999, 199)] {
        let fraction = Fraction::from_hundredths_of_percent(hundredths);
        assert_eq!(
            StateOfCharge::from(fraction).as_half_percent(),
            half_percent
        );
    }
    for hundredths in [10_050, 12_800, u16::MAX] {
        let fraction = Fraction::from_hundredths_of_percent(hundredths);
        assert_eq!(StateOfCharge::from(fraction), StateOfCharge::FULL);
    }
}

#[test]
fn the_alive_counter_wraps_after_15() {
    assert_eq!(AliveCounter::new(14).next(), AliveCounter::new(15));
    assert_eq!(AliveCounter::new(15).next(), AliveCounter::new(0));
    assert_eq!(AliveCounter::new(0x25).get(), 5);
}

/// One message of each kind from each sender.
fn every_message() -> [Message; 20] {
    [
        Message::ContactorCommand(ContactorCommand::default()),
        Message::BmsStatus(Bms::Front, BmsStatus::default()),
        Message::BmsStatus(Bms::Rear, BmsStatus::default()),
        Message::BmsMeasurements(Bms::Front, BmsMeasurements::default()),
        Message::BmsMeasurements(Bms::Rear, BmsMeasurements::default()),
        Message::CellExtremes(Bms::Front, CellExtremes::default()),
        Message::CellExtremes(Bms::Rear, CellExtremes::default()),
        Message::CellVoltages(Bms::Front, CellVoltages::default()),
        Message::CellVoltages(Bms::Rear, CellVoltages::default()),
        Message::CellTemperatures(Bms::Front, CellTemperatures::default()),
        Message::CellTemperatures(Bms::Rear, CellTemperatures::default()),
        Message::VehicleStatus(VehicleStatus::default()),
        Message::TripStatus(TripStatus::default()),
        Message::FaultStatus(FaultStatus::default()),
        Message::VcmState(vcm::State::default()),
        Message::VcmMotion(vcm::Motion::default()),
        Message::VcmAccelerator(vcm::Accelerator::default()),
        Message::VcmSupervisor(None),
        Message::VcmVoltages(vcm::Voltages::default()),
        Message::VcmLoads(vcm::Loads::default()),
    ]
}

/// The fields as one text each.
fn shown(message: Message) -> Vec<String> {
    message
        .fields()
        .map(|Field { text, reading }| {
            let text = format!("{}: {reading} {}", text.name, reading.unit());
            text.trim_end().into()
        })
        .collect()
}

#[test]
fn every_field_has_a_name_of_its_own_and_a_description() {
    for message in every_message() {
        let fields: Vec<_> = message.kind().fields().collect();
        assert!(!fields.is_empty(), "{message:?}");

        for (index, field) in fields.iter().enumerate() {
            assert!(field.description.ends_with('.'), "{field:?}");
            let is_new = fields[..index].iter().all(|other| other.name != field.name);
            assert!(is_new, "{message:?}: {field:?}");
        }
    }
}

#[test]
fn a_message_shows_its_values_with_their_units() {
    let motion = vcm::Motion {
        motor_rpm: Some(-4_686),
        speed: None,
        torque: MillinewtonMetres::new(-84_050),
    };
    assert_eq!(
        shown(Message::VcmMotion(motion)),
        [
            "Motor speed: -4686 rpm",
            "Speed of the car: Unknown",
            "Torque request: -84.05 Nm"
        ]
    );
}

#[test]
fn the_cells_and_the_sensors_have_their_number_in_the_pack() {
    let voltages = CellVoltages {
        group: Group::new(23).unwrap(),
        voltages: [CellVoltage::from_millivolts(3_652), None],
    };
    assert_eq!(
        shown(Message::CellVoltages(Bms::Rear, voltages)),
        [
            "First cell: 46",
            "Voltage of the first: 3.652 V",
            "Voltage of the second: Unknown"
        ]
    );

    let temperatures = CellTemperatures {
        group: Group::new(2).unwrap(),
        temperatures: [21, 22, 23, 24].map(Celsius::from_degrees),
    };
    assert_eq!(
        shown(Message::CellTemperatures(Bms::Rear, temperatures)),
        [
            "First sensor: 8",
            "Temperature of the first: 21 °C",
            "Temperature of the second: 22 °C",
            "Temperature of the third: 23 °C",
            "Temperature of the fourth: 24 °C"
        ]
    );
}

#[test]
fn a_state_shows_its_reason_or_none() {
    let shown_state = |state| {
        let status = BmsStatus {
            state,
            ..BmsStatus::default()
        };
        shown(Message::BmsStatus(Bms::Front, status))[..2].to_vec()
    };
    assert_eq!(
        shown_state(BmsState::Tripped(TripReason::OpenRequestIgnored)),
        ["State: Tripped", "Reason: Open request ignored"]
    );
    assert_eq!(
        shown_state(BmsState::Following),
        ["State: Following", "Reason: None"]
    );
}

#[test]
fn a_fault_status_shows_its_report_or_none() {
    let report = FaultReport {
        code: FaultCode::Known(Fault::BmsTrip),
        severity: Severity::Stop,
        bms: Some((Bms::Rear, BmsReason::Trip(TripReason::CurrentHigh))),
        position: 2,
        count: 3,
    };
    assert_eq!(
        shown(Message::FaultStatus(FaultStatus::Latched(report))),
        [
            "Fault: BMS tripped",
            "Severity: Stop",
            "BMS: Rear",
            "BMS reason: Current too high",
            "Report: 2",
            "Reports: 3"
        ]
    );
    let none = shown(Message::FaultStatus(FaultStatus::NoFault));
    assert!(
        none.iter().all(|field| field.ends_with(": None")),
        "{none:?}"
    );
}

/// Contents that decode, to change one field at a time in. Some fields only have a
/// value beside another one.
fn contents(kind: Kind) -> Vec<[u8; 6]> {
    let more: &[[u8; 6]] = match kind {
        Kind::BmsStatus(_) => &[[0x40, 1, 0, 0, 0, 0], [0x80, 4, 0, 0, 0, 0]],
        Kind::FaultStatus => &[[25, 3, 0x24, 1, 9, 0]],
        _ => &[],
    };
    [&[[0; 6]], more].concat()
}

/// The readings of a frame, `None` when it does not decode.
fn readings(kind: Kind, [a, b, c, d, e, f]: [u8; 6]) -> Option<Vec<Reading>> {
    let data = sealed(kind.id(), [a, b, c, d, e, f, 0]);
    let (message, _) = Message::decode(kind.id(), &data).ok()?;
    Some(message.fields().map(|field| field.reading).collect())
}

/// Flips each bit, and looks which readings change.
#[test]
fn every_field_is_where_its_table_says() {
    for kind in every_message().map(|message| message.kind()) {
        let fields: Vec<_> = kind.fields().collect();
        let mut seen = std::vec![false; fields.len()];
        for content in contents(kind) {
            let before = readings(kind, content).unwrap();
            for bit in 0..48 {
                let mut flipped = content;
                flipped[5 - usize::from(bit / 8)] ^= 1 << (bit % 8);
                let Some(after) = readings(kind, flipped) else {
                    continue;
                };
                let owner = fields.iter().position(|field| field.bits.has(bit));
                // These decide whether other fields have a value.
                let deciding: &[&str] = match kind {
                    Kind::BmsStatus(_) | Kind::VcmSupervisor => &["State"],
                    Kind::FaultStatus => &["Fault", "BMS"],
                    _ => &[],
                };
                let decides = owner.is_some_and(|owner| deciding.contains(&fields[owner].name));
                for (index, field) in fields.iter().enumerate() {
                    let changed = before[index] != after[index];
                    if owner == Some(index) {
                        seen[index] |= changed;
                    } else {
                        assert!(!changed || decides, "{kind:?} bit {bit}: {field:?}");
                    }
                }
            }
        }
        for (field, seen) in fields.iter().zip(seen) {
            assert!(seen, "{kind:?}: {field:?}");
        }
    }
}

/// Puts numbers into each field, and compares the readings with what its format
/// says about them.
#[test]
fn every_field_has_the_format_that_its_table_says() {
    for kind in every_message().map(|message| message.kind()) {
        for (index, field) in kind.fields().enumerate() {
            let content = *contents(kind).last().unwrap();
            let read = |number| {
                readings(kind, field.bits.put(content, number)).map(|readings| readings[index])
            };
            let text = |number| read(number).map(|reading| reading.to_string());
            match field.format {
                Format::Flag(words) => {
                    assert_eq!(field.bits.count(), 1, "{field:?}");
                    for (number, word) in (0..).zip(words) {
                        assert_eq!(text(number).as_deref(), Some(word), "{field:?}");
                    }
                }
                Format::Codes(name) => {
                    for code in 0..1 << field.bits.count() {
                        let name = name(u8::try_from(code).unwrap());
                        assert_eq!(text(code).as_deref(), name, "{kind:?} {code}: {field:?}");
                    }
                }
                Format::Number {
                    step,
                    is_signed,
                    special,
                } => {
                    let number = |number| match read(number) {
                        Some(Reading::Number {
                            number,
                            decimals,
                            unit,
                        }) => (number, decimals, unit),
                        other => panic!("{field:?}: {other:?}"),
                    };
                    let (one, decimals, unit) = number(1);
                    let (two, ..) = number(2);
                    let found = Reading::number(two - one, decimals, unit).to_string();
                    let found = match found.split_once('.') {
                        Some(_) => found.trim_end_matches('0').trim_end_matches('.'),
                        None => &found,
                    };
                    assert_eq!(format!("{found} {unit}").trim_end(), step, "{field:?}");

                    if is_signed {
                        let minus_one = u32::MAX >> (32 - field.bits.count());
                        assert_eq!(number(minus_one).0, one - two, "{field:?}");
                    }
                    for &(number, word) in special {
                        assert_eq!(text(number).as_deref(), Some(word), "{field:?}");
                    }
                }
                Format::Text(_) => {}
            }
        }
    }
}

#[test]
fn a_silent_supervisor_has_no_values() {
    let silent = shown(Message::VcmSupervisor(None));
    assert_eq!(silent[0], "State: Silent");
    assert!(silent[1..].iter().all(|field| field.ends_with(": Unknown")));
}

/// The pins of these three are low while their switch is closed.
#[test]
fn a_switch_shows_as_closed_and_not_as_the_level_of_its_pin() {
    for (level, to_ground, to_supply) in [(false, "Closed", "Open"), (true, "Open", "Closed")] {
        let fields = shown(Message::VcmState(vcm::State {
            switches: vcm::Switches {
                pedal_home: level,
                lock_fb: level,
                chg_stop: level,
                interlock: level,
                ..vcm::Switches::default()
            },
            ..vcm::State::default()
        }));
        for (name, word) in [
            ("Pedal home switch", to_ground),
            ("Inlet lock switch", to_ground),
            ("Charge stop button", to_ground),
            ("Interlock loop", to_supply),
        ] {
            assert!(fields.contains(&format!("{name}: {word}")), "{fields:?}");
        }
    }
}

#[test]
fn every_message_has_its_own_identifier() {
    assert_eq!(
        every_message().map(|message| message.id()),
        [
            0x100, 0x111, 0x112, 0x121, 0x122, 0x201, 0x202, 0x301, 0x302, 0x311, 0x312, 0x600,
            0x610, 0x620, 0x630, 0x631, 0x632, 0x633, 0x634, 0x635
        ]
    );
}

/// The VCM has the identifiers 0x631 to 0x635 for itself.
#[test]
fn the_low_bits_of_an_identifier_are_the_sender() {
    for message in every_message() {
        if !(VCM_MOTION_ID..=VCM_LOADS_ID).contains(&message.id()) {
            assert_eq!(message.id() & 0x0f, u16::from(message.sender().get()));
        }
    }
}

#[test]
fn only_messages_from_the_vcm_keep_a_node_awake() {
    for message in every_message() {
        let from_bms = matches!(
            message,
            Message::BmsStatus(..)
                | Message::BmsMeasurements(..)
                | Message::CellExtremes(..)
                | Message::CellVoltages(..)
                | Message::CellTemperatures(..)
        );
        assert_eq!(message.keeps_awake(), !from_bms);
    }
}

#[test]
fn the_identifiers_are_free_of_the_boot_protocol_and_the_bus_tests() {
    let boot_protocol = boot_protocol::BLOCK_DATA_BASE_ID..=boot_protocol::WAKEUP_ID;

    for id in every_message().map(|message| message.id()) {
        assert!(!boot_protocol.contains(&id));
        assert_ne!(id, boot_protocol::BUS_TEST_ID);
        assert_ne!(id, boot_protocol::BUS_TEST_ECHO_ID);
    }
}

/// A driver's frame, as embassy-stm32 has one.
#[derive(Debug, PartialEq, Eq)]
struct DriverFrame {
    id: embedded_can::Id,
    remote: bool,
    data: [u8; 8],
}

impl embedded_can::Frame for DriverFrame {
    fn new(id: impl Into<embedded_can::Id>, data: &[u8]) -> Option<Self> {
        Some(Self {
            id: id.into(),
            remote: false,
            data: data.try_into().ok()?,
        })
    }

    fn new_remote(id: impl Into<embedded_can::Id>, _dlc: usize) -> Option<Self> {
        Some(Self {
            id: id.into(),
            remote: true,
            data: [0; 8],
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
        8
    }

    fn data(&self) -> &[u8] {
        &self.data
    }
}

#[test]
fn a_driver_frame_round_trips() {
    let message = Message::VehicleStatus(STATUS);
    let counter = AliveCounter::new(1);
    let frame: DriverFrame = message.to_can(counter).unwrap();

    assert_eq!(Message::from_can(&frame), Ok((message, counter)));
}

#[test]
fn extended_and_remote_driver_frames_are_unknown() {
    let data = Message::VehicleStatus(STATUS).encode(AliveCounter::default());
    let extended = embedded_can::ExtendedId::new(VEHICLE_STATUS_ID.into()).unwrap();
    let standard = embedded_can::StandardId::new(VEHICLE_STATUS_ID).unwrap();

    let frame = <DriverFrame as embedded_can::Frame>::new(extended, &data).unwrap();
    assert_eq!(Message::from_can(&frame), Err(Error::UnknownFrame));

    let frame = <DriverFrame as embedded_can::Frame>::new_remote(standard, 8).unwrap();
    assert_eq!(Message::from_can(&frame), Err(Error::UnknownFrame));
}

/// The codes are written out here, so that a change of one fails.
#[test]
fn the_states_and_the_directions_have_these_codes() {
    for (code, state) in [
        (0, VehicleState::Standby),
        (1, VehicleState::Ready),
        (2, VehicleState::Charging),
        (3, VehicleState::Fault),
    ] {
        assert_eq!(state as u8, code);
    }
    for (code, direction) in [
        (0, Direction::Neutral),
        (1, Direction::Drive),
        (2, Direction::Reverse),
    ] {
        assert_eq!(direction as u8, code);
    }
}
