use super::*;
use ecu_core::{Distance, Fraction, Power, Speed};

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
fn every_message() -> [Message; 18] {
    let values = CellValues::Voltages(VoltageGroup::default(), [None; 2]);

    [
        Message::ContactorCommand(ContactorCommand::default()),
        Message::BmsStatus(Bms::Front, BmsStatus::default()),
        Message::BmsStatus(Bms::Rear, BmsStatus::default()),
        Message::BmsMeasurements(Bms::Front, BmsMeasurements::default()),
        Message::BmsMeasurements(Bms::Rear, BmsMeasurements::default()),
        Message::CellExtremes(Bms::Front, CellExtremes::default()),
        Message::CellExtremes(Bms::Rear, CellExtremes::default()),
        Message::CellValues(Bms::Front, values),
        Message::CellValues(Bms::Rear, values),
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

#[test]
fn every_message_has_its_own_identifier() {
    assert_eq!(
        every_message().map(|message| message.id()),
        [
            0x100, 0x111, 0x112, 0x121, 0x122, 0x201, 0x202, 0x301, 0x302, 0x600, 0x610, 0x620,
            0x630, 0x631, 0x632, 0x633, 0x634, 0x635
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
                | Message::CellValues(..)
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
