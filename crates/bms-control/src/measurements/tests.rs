use super::*;

const CURRENT: Milliamperes = Milliamperes::new(42_000);

const fn ms(millis: u32) -> Instant {
    Instant::from_millis(millis)
}

fn volts(millivolts: u16) -> CellVoltage {
    CellVoltage::from_millivolts(millivolts).unwrap()
}

fn celsius(degrees: i8) -> Celsius {
    Celsius::from_degrees(degrees).unwrap()
}

fn board() -> BoardReading {
    BoardReading {
        cells: Some([volts(3_700); CELLS_PER_BOARD]),
        temperatures: Some([celsius(20); SENSORS_PER_BOARD]),
    }
}

/// Every value measured at `now`.
fn measured(now: Instant) -> Measurements {
    let mut measurements = Measurements::new();
    measurements.update_boards(now, &[board(); BOARDS]);
    measurements.update_current(now, Some(CURRENT));
    measurements
}

fn sent(deciamperes: i16, count: u8) -> Numbered<Option<StringCurrent>> {
    Numbered {
        message: StringCurrent::from_deciamperes(deciamperes),
        counter: AliveCounter::new(count),
    }
}

#[test]
fn the_age_decides_at_these_borders() {
    let measurements = measured(ms(1_000));

    for (now, expected) in [
        (1_000, Measured::Valid(CURRENT)),
        // One missed reading of the cells.
        (1_200, Measured::Valid(CURRENT)),
        (1_249, Measured::Valid(CURRENT)),
        (1_250, Measured::Stale(CURRENT)),
        (1_499, Measured::Stale(CURRENT)),
        (1_500, Measured::Invalid),
        (9_000, Measured::Invalid),
    ] {
        assert_eq!(measurements.current(ms(now)), expected, "{now} ms");
        assert_eq!(measurements.freshness(ms(now)), expected.freshness());
        assert_eq!(
            measurements.cells(ms(now))[5].freshness(),
            expected.freshness()
        );
        assert_eq!(
            measurements.temperatures(ms(now))[5].freshness(),
            expected.freshness()
        );
    }
}

/// Each value is measured in turn, and all but the last are not enough.
#[test]
fn everything_is_invalid_until_each_value_has_been_read() {
    let now = ms(10);
    let mut measurements = Measurements::new();
    assert_eq!(measurements.freshness(now), Freshness::Invalid);

    measurements.update_current(now, Some(CURRENT));
    for index in 0..BOARDS {
        for reading in [
            BoardReading {
                temperatures: None,
                ..board()
            },
            BoardReading {
                cells: None,
                ..board()
            },
        ] {
            assert_eq!(measurements.freshness(now), Freshness::Invalid);
            let mut readings = [BoardReading::default(); BOARDS];
            readings[index] = reading;
            measurements.update_boards(now, &readings);
        }
    }
    assert_eq!(measurements.freshness(now), Freshness::Valid);
}

#[test]
fn a_missing_current_is_invalid_even_with_every_board() {
    let mut measurements = Measurements::new();
    measurements.update_boards(ms(0), &[board(); BOARDS]);

    assert_eq!(measurements.freshness(ms(0)), Freshness::Invalid);
}

#[test]
fn one_silent_board_among_six_decides_for_all() {
    for silent in 0..BOARDS {
        let mut measurements = measured(ms(0));
        let mut readings = [board(); BOARDS];
        readings[silent] = BoardReading::default();
        for now in (100..=500).step_by(100) {
            measurements.update_boards(ms(now), &readings);
            measurements.update_current(ms(now), Some(CURRENT));

            let expected = match now {
                ..250 => Freshness::Valid,
                250..500 => Freshness::Stale,
                _ => Freshness::Invalid,
            };
            assert_eq!(measurements.freshness(ms(now)), expected, "{now} ms");
        }

        // The other boards are still known.
        for (index, cells) in measurements.cells(ms(500)).into_iter().enumerate() {
            assert_eq!(cells == Measured::Invalid, index == silent);
        }
    }
}

#[test]
fn a_broken_sensor_does_not_hide_the_cells_of_its_board() {
    let mut measurements = measured(ms(0));
    let mut readings = [board(); BOARDS];
    readings[2].temperatures = None;
    for now in (100..=500).step_by(100) {
        measurements.update_boards(ms(now), &readings);
        measurements.update_current(ms(now), Some(CURRENT));
    }

    assert_eq!(measurements.freshness(ms(500)), Freshness::Invalid);
    assert_eq!(measurements.temperatures(ms(500))[2], Measured::Invalid);
    assert_eq!(
        measurements.cells(ms(500))[2],
        Measured::Valid([volts(3_700); CELLS_PER_BOARD])
    );
}

#[test]
fn a_new_value_replaces_an_old_one_and_its_age() {
    let mut measurements = measured(ms(0));
    measurements.update_current(ms(400), Some(Milliamperes::new(-5_000)));

    assert_eq!(
        measurements.current(ms(600)),
        Measured::Valid(Milliamperes::new(-5_000))
    );
}

#[test]
fn the_rear_bms_loses_a_current_that_stops_arriving() {
    let mut measurements = Measurements::new();
    measurements.receive_current(ms(0), sent(-120, 0));

    let current = Milliamperes::new(-12_000);
    assert_eq!(measurements.current(ms(249)), Measured::Valid(current));
    assert_eq!(measurements.current(ms(250)), Measured::Stale(current));
    assert_eq!(measurements.current(ms(500)), Measured::Invalid);
}

/// A front BMS that hangs can still send, with content that does not change.
#[test]
fn a_repeated_counter_is_not_a_new_current() {
    let mut measurements = Measurements::new();
    for now in (0..=500).step_by(10) {
        measurements.receive_current(ms(now), sent(120, 7));
    }

    assert_eq!(measurements.current(ms(500)), Measured::Invalid);
    measurements.receive_current(ms(510), sent(130, 8));
    assert_eq!(
        measurements.current(ms(510)),
        Measured::Valid(Milliamperes::new(13_000))
    );
}

#[test]
fn an_unknown_current_does_not_reset_the_age() {
    let mut measurements = Measurements::new();
    measurements.receive_current(ms(0), sent(120, 0));
    for count in 1..=50 {
        let now = ms(u32::from(count) * 10);
        measurements.receive_current(now, sent(i16::MIN, count));
    }

    assert_eq!(measurements.current(ms(500)), Measured::Invalid);
}

#[test]
fn it_works_across_the_wrap_of_the_clock() {
    let measurements = measured(ms(u32::MAX - 99));

    assert_eq!(measurements.freshness(ms(149)), Freshness::Valid);
    assert_eq!(measurements.freshness(ms(150)), Freshness::Stale);
    assert_eq!(measurements.freshness(ms(400)), Freshness::Invalid);
}

#[test]
fn the_sum_of_the_cells_needs_every_cell_valid() {
    let reading = BoardReading {
        cells: Some([CellVoltage::from_millivolts(3_700).unwrap(); CELLS_PER_BOARD]),
        temperatures: None,
    };
    let mut last_missing = [reading; BOARDS];
    last_missing[BOARDS - 1] = BoardReading::default();

    let mut measurements = Measurements::new();
    measurements.update_boards(Instant::ZERO, &last_missing);
    assert_eq!(measurements.cell_sum(Instant::ZERO), None);

    measurements.update_boards(Instant::ZERO, &[reading; BOARDS]);
    let sum = Some(Millivolts::new(177_600));
    assert_eq!(measurements.cell_sum(Instant::from_millis(249)), sum);
    // The last board is stale, and the others are not.
    measurements.update_boards(Instant::from_millis(249), &last_missing);
    assert_eq!(measurements.cell_sum(Instant::from_millis(250)), None);
}
