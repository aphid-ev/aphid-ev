//! The messages between the VCM and the BMS controllers. The CRC bytes come
//! from a separate implementation in Python.

use super::*;
use ecu_core::{Milliamperes, Millivolts};

fn assert_bytes(message: Message, id: u16, counter: u8, bytes: [u8; 8]) {
    let counter = AliveCounter::new(counter);

    assert_eq!(message.id(), id);
    assert_eq!(message.encode(counter), bytes);
    assert_eq!(Message::decode(id, &bytes), Ok((message, counter)));
}

fn status(content: [u8; 6]) -> Result<BmsStatus, Error> {
    let [a, b, c, d, e, f] = content;
    let id = Bms::Front.node().get() as u16 + BMS_STATUS_BASE_ID;
    match Message::decode(id, &sealed(id, [a, b, c, d, e, f, 0]))? {
        (Message::BmsStatus(Bms::Front, status), _) => Ok(status),
        other => panic!("{other:?}"),
    }
}

#[test]
fn contactor_command_has_these_bytes() {
    assert_bytes(
        Message::ContactorCommand(ContactorCommand {
            front: Contactors {
                negative: true,
                positive: true,
                precharge: true,
            },
            rear: RearContactors {
                negative: true,
                positive: false,
            },
            fault_clear: true,
            balance_to: None,
        }),
        0x100,
        1,
        [0xf4, 0, 0, 0, 0, 0, 0x01, 0x2c],
    );
    assert_bytes(
        Message::ContactorCommand(ContactorCommand {
            front: Contactors {
                precharge: true,
                ..Contactors::default()
            },
            rear: RearContactors {
                negative: false,
                positive: true,
            },
            fault_clear: false,
            balance_to: None,
        }),
        0x100,
        2,
        [0x28, 0, 0, 0, 0, 0, 0x02, 0x60],
    );
    assert_bytes(
        Message::ContactorCommand(ContactorCommand {
            front: Contactors {
                precharge: true,
                ..Contactors::default()
            },
            rear: RearContactors {
                negative: false,
                positive: true,
            },
            fault_clear: false,
            balance_to: CellVoltage::from_millivolts(3687),
        }),
        0x100,
        3,
        [0x28, 0x0e, 0x67, 0, 0, 0, 0x03, 0xdc],
    );
}

/// Zeros are what a VCM without the field sends, and `0xffff` is an unknown
/// voltage in the other messages.
#[test]
fn a_command_without_a_target_does_not_balance() {
    for bytes in [[0, 0], [0xff, 0xff]] {
        let [high, low] = bytes;
        assert_eq!(
            ContactorCommand::from_bytes([0, high, low, 0, 0, 0]),
            Ok(ContactorCommand::default())
        );
    }

    let zero = ContactorCommand {
        balance_to: CellVoltage::from_millivolts(0),
        ..ContactorCommand::default()
    };
    assert_eq!(
        ContactorCommand::from_bytes(zero.to_bytes()),
        Ok(ContactorCommand::default())
    );
}

#[test]
fn string_charge_has_these_bytes() {
    assert_bytes(
        Message::StringCharge(StringCharge::from_milliampere_seconds(-1_234_567)),
        0x131,
        10,
        [0xff, 0xed, 0x29, 0x79, 0, 0, 0x0a, 0xca],
    );
    // The lowest sum is a value like any other, and not an unknown one.
    assert_bytes(
        Message::StringCharge(StringCharge::from_milliampere_seconds(i32::MIN)),
        0x131,
        11,
        [0x80, 0, 0, 0, 0, 0, 0x0b, 0x71],
    );
}

#[test]
fn only_the_front_bms_sends_the_string_charge() {
    let message = Message::StringCharge(StringCharge::default());

    assert_eq!(message.sender(), NodeId::FRONT_BMS);
    assert!(!message.keeps_awake());
    for id in [0x130, 0x132] {
        assert_eq!(
            Message::decode(id, &sealed(id, [0; 7])),
            Err(Error::UnknownFrame)
        );
    }
}

#[test]
fn the_charge_between_two_sums_is_right_across_the_wrap() {
    for start in [0, -5, i32::MAX - 10, i32::MIN + 10] {
        for charge in [0, 1, -1, 468_000_000, -468_000_000, i32::MAX, i32::MIN] {
            let earlier = StringCharge::from_milliampere_seconds(start);
            let later = StringCharge::from_milliampere_seconds(start.wrapping_add(charge));

            assert_eq!(later.milliampere_seconds_since(earlier), charge);
        }
    }
}

#[test]
fn each_contactor_has_its_own_bit() {
    let open = ContactorCommand::default();
    assert_eq!(open.to_bytes(), [0; 6]);

    let mut commands = [open; 6];
    commands[0].front.negative = true;
    commands[1].front.positive = true;
    commands[2].front.precharge = true;
    commands[3].rear.negative = true;
    commands[4].rear.positive = true;
    commands[5].fault_clear = true;

    for (command, bit) in commands.into_iter().zip([7, 6, 5, 4, 3, 2]) {
        assert_eq!(command.to_bytes(), [1 << bit, 0, 0, 0, 0, 0]);
        assert_eq!(
            ContactorCommand::from_bytes(command.to_bytes()),
            Ok(command)
        );
    }
}

#[test]
fn reserved_bits_of_the_command_close_nothing() {
    assert_eq!(
        ContactorCommand::from_bytes([0x03, 0, 0, 0xff, 0xff, 0xff]),
        Ok(ContactorCommand::default())
    );
}

#[test]
fn each_bms_takes_its_own_part_of_the_command() {
    let command = ContactorCommand {
        front: Contactors {
            negative: true,
            positive: false,
            precharge: true,
        },
        rear: RearContactors {
            negative: false,
            positive: true,
        },
        fault_clear: false,
        balance_to: None,
    };

    assert_eq!(command.contactors(Bms::Front), command.front);
    assert_eq!(
        command.contactors(Bms::Rear),
        Contactors {
            negative: false,
            positive: true,
            precharge: false,
        }
    );
}

#[test]
fn bms_status_has_these_bytes() {
    assert_bytes(
        Message::BmsStatus(
            Bms::Front,
            BmsStatus {
                state: BmsState::Tripped(TripReason::CellVoltageLow),
                contactors: Contactors {
                    negative: false,
                    positive: true,
                    precharge: true,
                },
                safe_power: true,
                stack_voltage_fault: true,
                contact_mismatch: false,
                open_request: Some(OpenReason::CurrentHigh),
                discharge_limit: CurrentLimit::from_deciamperes(3000).unwrap(),
                charge_limit: CurrentLimit::from_deciamperes(105).unwrap(),
                state_of_charge: StateOfCharge::from_half_percent(153),
            },
        ),
        0x111,
        4,
        [0x9e, 0x52, 0xbb, 0x80, 0x69, 0x99, 0x04, 0xb5],
    );
}

#[test]
fn every_flag_of_the_status_has_its_own_bit() {
    let mut flags = [BmsStatus {
        state: BmsState::Following,
        ..BmsStatus::default()
    }; 6];
    flags[0].contactors.negative = true;
    flags[1].contactors.positive = true;
    flags[2].contactors.precharge = true;
    flags[3].safe_power = true;
    flags[4].stack_voltage_fault = true;
    flags[5].contact_mismatch = true;

    for (flag, bit) in flags.into_iter().zip([5, 4, 3, 2, 1, 0]) {
        assert_eq!(flag.to_bytes(), [1 << bit, 0, 0, 0, 0, 0xff]);
        assert_eq!(BmsStatus::from_bytes(flag.to_bytes()), Ok(flag));
    }
}

#[test]
fn every_state_and_reason_round_trips() {
    let states = [
        BmsState::Following,
        BmsState::Blocked(BlockReason::CommandLost),
        BmsState::Blocked(BlockReason::SafePowerLost),
        BmsState::Blocked(BlockReason::Started),
        BmsState::Blocked(BlockReason::NotPrecharged),
        BmsState::Blocked(BlockReason::Other),
        BmsState::Tripped(TripReason::CellVoltageHigh),
        BmsState::Tripped(TripReason::CellVoltageLow),
        BmsState::Tripped(TripReason::TemperatureHigh),
        BmsState::Tripped(TripReason::CurrentHigh),
        BmsState::Tripped(TripReason::OpenRequestIgnored),
        BmsState::Tripped(TripReason::Other),
    ];
    let requests = [
        None,
        Some(OpenReason::CellVoltageHigh),
        Some(OpenReason::CellVoltageLow),
        Some(OpenReason::TemperatureHigh),
        Some(OpenReason::TemperatureLow),
        Some(OpenReason::CurrentHigh),
        Some(OpenReason::MeasurementLost),
        Some(OpenReason::Other),
    ];

    for state in states {
        for open_request in requests {
            let expected = BmsStatus {
                state,
                open_request,
                ..BmsStatus::default()
            };
            assert_eq!(status(expected.to_bytes()), Ok(expected));
        }
    }
}

/// A BMS with newer firmware must not look like one that is lost.
#[test]
fn an_unknown_reason_still_counts() {
    assert_eq!(
        status([0x00, 0xe0, 0, 0, 0, 0xff]).unwrap().open_request,
        Some(OpenReason::Other)
    );
    assert_eq!(
        status([0x40, 0x0e, 0, 0, 0, 0xff]).unwrap().state,
        BmsState::Blocked(BlockReason::Other)
    );
    for reason in [0x00, 0x0e] {
        assert_eq!(
            status([0x80, reason, 0, 0, 0, 0xff]).unwrap().state,
            BmsState::Tripped(TripReason::Other)
        );
    }
}

#[test]
fn unknown_values_of_the_status_are_rejected() {
    assert_eq!(status([0xc0, 0, 0, 0, 0, 0xff]), Err(Error::BadValue));
    assert_eq!(status([0, 0, 0, 0, 0, 201]), Err(Error::BadValue));
}

#[test]
fn the_reason_of_a_start_has_this_code() {
    let bytes = BmsStatus::default().to_bytes();

    assert_eq!(bytes, [0x40, 0x03, 0, 0, 0, 0xff]);
}

#[test]
fn a_block_without_precharge_has_this_code() {
    let status = BmsStatus {
        state: BmsState::Blocked(BlockReason::NotPrecharged),
        ..BmsStatus::default()
    };

    assert_eq!(status.to_bytes(), [0x40, 0x04, 0, 0, 0, 0xff]);
}

#[test]
fn the_default_status_is_blocked_and_allows_no_current() {
    let status = BmsStatus::default();

    assert_eq!(status.state, BmsState::Blocked(BlockReason::Started));
    assert_eq!(status.discharge_limit, CurrentLimit::ZERO);
    assert_eq!(status.charge_limit, CurrentLimit::ZERO);
}

#[test]
fn the_two_limits_do_not_mix() {
    let limits = [CurrentLimit::ZERO, CurrentLimit::MAX];

    for first in limits {
        for second in limits {
            let bytes = CurrentLimit::encode_pair(first, second);
            assert_eq!(CurrentLimit::decode_pair(bytes), (first, second));
        }
    }
}

#[test]
fn bms_measurements_have_these_bytes() {
    assert_bytes(
        Message::BmsMeasurements(
            Bms::Front,
            BmsMeasurements {
                stack: PackVoltage::from_centivolts(17_760),
                output: PackVoltage::from_centivolts(17_755),
                current: StringCurrent::from_deciamperes(-123),
            },
        ),
        0x121,
        5,
        [0x45, 0x60, 0x45, 0x5b, 0xff, 0x85, 0x05, 0xe6],
    );
    assert_bytes(
        Message::BmsMeasurements(
            Bms::Rear,
            BmsMeasurements {
                stack: PackVoltage::from_centivolts(17_760),
                output: None,
                current: None,
            },
        ),
        0x122,
        6,
        [0x45, 0x60, 0xff, 0xff, 0x80, 0x00, 0x06, 0xe3],
    );
}

#[test]
fn cell_extremes_have_these_bytes() {
    assert_bytes(
        Message::CellExtremes(
            Bms::Front,
            CellExtremes {
                min_voltage: CellVoltage::from_millivolts(3687),
                max_voltage: CellVoltage::from_millivolts(3702),
                min_temperature: Celsius::from_degrees(-5),
                max_temperature: Celsius::from_degrees(21),
            },
        ),
        0x201,
        7,
        [0x0e, 0x67, 0x0e, 0x76, 0xfb, 0x15, 0x07, 0xa8],
    );
}

#[test]
fn cell_values_have_these_bytes() {
    assert_bytes(
        Message::CellValues(
            Bms::Rear,
            CellValues::Voltages(
                VoltageGroup::new(23).unwrap(),
                [CellVoltage::from_millivolts(3700), None],
            ),
        ),
        0x302,
        8,
        [0x17, 0x0e, 0x74, 0xff, 0xff, 0x00, 0x08, 0x5b],
    );
    assert_bytes(
        Message::CellValues(
            Bms::Rear,
            CellValues::Temperatures(
                TemperatureGroup::new(2).unwrap(),
                [
                    Celsius::from_degrees(21),
                    Celsius::from_degrees(-5),
                    None,
                    Celsius::from_degrees(22),
                ],
            ),
        ),
        0x302,
        9,
        [0x1a, 0x15, 0xfb, 0x80, 0x16, 0x00, 0x09, 0xff],
    );
}

#[test]
fn an_index_after_the_last_group_is_rejected() {
    for index in 0..=u8::MAX {
        assert_eq!(
            CellValues::from_bytes([index, 0, 0, 0, 0, 0]).is_ok(),
            index < 27
        );
    }
    assert_eq!(VoltageGroup::new(24), None);
    assert_eq!(TemperatureGroup::new(3), None);
}

#[test]
fn the_unknown_marks_are_not_values() {
    assert_eq!(PackVoltage::from_centivolts(u16::MAX), None);
    assert_eq!(CellVoltage::from_millivolts(u16::MAX), None);
    assert_eq!(StringCurrent::from_deciamperes(i16::MIN), None);
    assert_eq!(Celsius::from_degrees(i8::MIN), None);
    assert_eq!(CurrentLimit::from_deciamperes(4096), None);
}

/// A value out of range stops at the end of the field and never turns into
/// the mark for an unknown value.
#[test]
fn conversions_from_units_saturate() {
    let huge = Millivolts::new(u32::MAX);
    assert_eq!(PackVoltage::from(huge), PackVoltage::MAX);
    assert_eq!(
        PackVoltage::from(Millivolts::new(655_350)),
        PackVoltage::MAX
    );
    assert_eq!(CellVoltage::from(huge), CellVoltage::MAX);
    assert_eq!(CellVoltage::from(Millivolts::new(65_535)), CellVoltage::MAX);

    let (low, high) = (Milliamperes::new(i32::MIN), Milliamperes::new(i32::MAX));
    assert_eq!(StringCurrent::from(low).as_deciamperes(), -i16::MAX);
    assert_eq!(StringCurrent::from(high).as_deciamperes(), i16::MAX);
    assert_eq!(CurrentLimit::from(low), CurrentLimit::ZERO);
    assert_eq!(CurrentLimit::from(high), CurrentLimit::MAX);
}

#[test]
fn conversions_keep_the_unit() {
    let voltage = PackVoltage::from(Millivolts::new(177_609));
    assert_eq!(voltage.as_centivolts(), 17_760);
    assert_eq!(Millivolts::from(voltage), Millivolts::new(177_600));

    let cell = CellVoltage::from(Millivolts::new(3_701));
    assert_eq!(Millivolts::from(cell), Millivolts::new(3_701));

    let current = StringCurrent::from(Milliamperes::new(-12_399));
    assert_eq!(current.as_deciamperes(), -123);
    assert_eq!(Milliamperes::from(current), Milliamperes::new(-12_300));

    let limit = CurrentLimit::from(Milliamperes::new(10_599));
    assert_eq!(limit.as_deciamperes(), 105);
    assert_eq!(Milliamperes::from(limit), Milliamperes::new(10_500));
}
