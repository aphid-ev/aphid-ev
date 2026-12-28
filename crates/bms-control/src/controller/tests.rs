use super::*;
use crate::current::RawCurrent;
use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, Received, SENSORS_PER_BOARD};
use crate::measurements::{Freshness, Measured};
use can2::{AliveCounter, CellVoltage, Celsius, Numbered, StringCurrent};

const CLOSED: Contactors = Contactors {
    negative: true,
    positive: true,
    precharge: false,
};

const fn raw(milliamperes: i32) -> RawCurrent {
    RawCurrent::new(Milliamperes::new(milliamperes))
}

/// Ten milliseconds of a constant current.
fn inputs(contactors: Contactors, milliamperes: i32) -> Inputs {
    let mut inputs = Inputs {
        contactors,
        ..Inputs::default()
    };
    inputs.currents[..10].fill(Some(raw(milliamperes)));
    inputs
}

/// Both controllers on one bus, stepped every 10 ms.
struct Bus {
    now: Instant,
    config: Config,
    front: BmsController,
    rear: BmsController,
    /// The charge that each has counted, and the gaps it has seen.
    counted: [i32; 2],
    gaps: [u32; 2],
}

impl Bus {
    fn new() -> Self {
        Self {
            now: Instant::ZERO,
            config: Config::default(),
            front: BmsController::new(Instant::ZERO, Bms::Front),
            rear: BmsController::new(Instant::ZERO, Bms::Rear),
            counted: [0; 2],
            gaps: [0; 2],
        }
    }

    /// Runs `steps` steps. `delivered` says whether the messages reach the
    /// rear BMS.
    fn run(&mut self, steps: u32, front: Inputs, delivered: bool) {
        for _ in 0..steps {
            self.now = self.now + Duration::from_millis(10);
            let sent = self
                .front
                .step(self.now, &front, &self.config)
                .string_charge;
            let rear = Inputs {
                received: Received {
                    string_charge: sent.filter(|_| delivered),
                    ..Received::default()
                },
                ..Inputs::default()
            };
            assert_eq!(
                self.rear.step(self.now, &rear, &self.config),
                Outputs::default()
            );

            for (index, bms) in [&self.front, &self.rear].into_iter().enumerate() {
                match bms.charge() {
                    Some(ChargeUpdate::Counted {
                        milliampere_seconds,
                        ..
                    }) => self.counted[index] += milliampere_seconds,
                    Some(ChargeUpdate::Gap { .. }) => self.gaps[index] += 1,
                    None => {}
                }
            }
        }
    }
}

#[test]
fn both_controllers_count_the_same_charge() {
    let mut bus = Bus::new();
    bus.run(50, inputs(Contactors::default(), 0), true);
    // 80 A out for 10 s, then 30 A in for 5 s.
    bus.run(1_000, inputs(CLOSED, 80_000), true);
    bus.run(500, inputs(CLOSED, -30_000), true);

    assert_eq!(bus.counted, [650_000; 2]);
    assert_eq!(bus.gaps, [0; 2]);
}

#[test]
fn the_offset_is_subtracted() {
    let mut bus = Bus::new();
    bus.run(50, inputs(Contactors::default(), 500), true);
    bus.run(1_000, inputs(CLOSED, 10_500), true);

    assert_eq!(bus.counted, [100_000; 2]);
}

#[test]
fn the_counter_stands_still_while_the_contactors_are_open() {
    let mut bus = Bus::new();
    bus.run(1_000, inputs(Contactors::default(), 700), true);
    assert_eq!(bus.counted, [0; 2]);
}

/// The precharge current goes through the shunt too.
#[test]
fn any_closed_output_counts() {
    for contactors in [
        Contactors {
            negative: true,
            ..Contactors::default()
        },
        Contactors {
            positive: true,
            ..Contactors::default()
        },
        Contactors {
            precharge: true,
            ..Contactors::default()
        },
    ] {
        let mut bus = Bus::new();
        bus.run(10, inputs(Contactors::default(), 0), true);
        bus.run(100, inputs(contactors, 5_000), true);

        assert_eq!(bus.counted, [5_000; 2], "{contactors:?}");
    }
}

#[test]
fn a_message_that_is_lost_loses_no_charge() {
    let mut bus = Bus::new();
    bus.run(10, inputs(CLOSED, 0), true);
    bus.run(100, inputs(CLOSED, 200_000), false);
    bus.run(100, inputs(CLOSED, 200_000), true);

    assert_eq!(bus.counted, [400_000; 2]);
    assert_eq!(bus.gaps, [0; 2]);
}

#[test]
fn a_restart_of_the_front_bms_is_a_gap_in_the_rear_one() {
    let mut bus = Bus::new();
    bus.run(10, inputs(CLOSED, 0), true);
    bus.run(1_000, inputs(CLOSED, 200_000), true);
    bus.front = BmsController::new(bus.now, Bms::Front);
    bus.run(10, inputs(CLOSED, 100_000), true);
    assert_eq!(bus.gaps, [0, 1]);

    let [_, before] = bus.counted;
    bus.run(100, inputs(CLOSED, 100_000), true);
    assert_eq!(bus.counted[1] - before, 100_000);
    assert_eq!(bus.gaps, [0, 1]);
}

#[test]
fn a_millisecond_without_a_measurement_adds_nothing() {
    let mut half = inputs(CLOSED, 100_000);
    half.currents[..5].fill(None);
    let mut bus = Bus::new();
    bus.run(10, inputs(CLOSED, 0), true);
    bus.run(100, half, true);

    assert_eq!(bus.counted, [50_000; 2]);
}

#[test]
fn a_late_step_takes_every_current() {
    let mut late = inputs(CLOSED, 100_000);
    late.currents.fill(Some(raw(100_000)));
    let mut front = BmsController::new(Instant::ZERO, Bms::Front);
    let first = front.step(
        Instant::from_millis(100),
        &inputs(CLOSED, 0),
        &Config::default(),
    );
    let second = front.step(Instant::from_millis(200), &late, &Config::default());

    assert_eq!(
        first.string_charge,
        Some(StringCharge::from_milliampere_seconds(0))
    );
    assert_eq!(
        second.string_charge,
        Some(StringCharge::from_milliampere_seconds(2_000))
    );
}

#[test]
fn the_front_bms_sends_at_the_period() {
    let mut front = BmsController::new(Instant::ZERO, Bms::Front);
    let sent: Vec<u32> = (1..=50)
        .map(|step| step * 10)
        .filter(|millis| {
            front
                .step(
                    Instant::from_millis(*millis),
                    &inputs(CLOSED, 0),
                    &Config::default(),
                )
                .string_charge
                .is_some()
        })
        .collect();

    assert_eq!(sent, [100, 200, 300, 400, 500]);
}

/// Another node cannot replace the front BMS's own measurement.
#[test]
fn the_front_bms_ignores_a_received_reading() {
    let mut front = BmsController::new(Instant::ZERO, Bms::Front);
    let mut inputs = inputs(CLOSED, 0);
    inputs.received.string_charge = Some(StringCharge::from_milliampere_seconds(77));
    front.step(Instant::from_millis(10), &inputs, &Config::default());

    assert_eq!(front.charge(), None);
}

/// The rear BMS has no shunt, so currents in its inputs mean nothing.
#[test]
fn the_rear_bms_sends_nothing() {
    let mut rear = BmsController::new(Instant::ZERO, Bms::Rear);
    for step in 1..=50 {
        let outputs = rear.step(
            Instant::from_millis(step * 10),
            &inputs(CLOSED, 50_000),
            &Config::default(),
        );
        assert_eq!(outputs, Outputs::default());
        assert_eq!(rear.charge(), None);
    }
}

/// One hour at 100.007 A, of which the gain leaves a part of 1 mA in every
/// millisecond.
#[test]
fn both_controllers_count_with_the_gain() {
    for (hundredths, expected) in [(9_500, 342_023_940), (10_500, 378_026_460)] {
        let mut bus = Bus::new();
        bus.config.current_gain = Fraction::from_hundredths_of_percent(hundredths);
        assert_eq!(bus.config.check(), Ok(()));
        bus.run(50, inputs(Contactors::default(), 0), true);
        bus.run(360_000, inputs(CLOSED, 100_007), true);

        assert_eq!(bus.counted, [expected; 2]);
        assert_eq!(bus.gaps, [0; 2]);
    }
}

/// The limits and the trips get the same corrected current as the counter,
/// also while the contactors are open.
#[test]
fn the_front_bms_measures_the_corrected_mean_current() {
    let config = Config {
        current_gain: Fraction::from_percent(105),
    };
    let mut front = BmsController::new(Instant::ZERO, Bms::Front);
    for step in 0..30 {
        let now = Instant::from_millis(step * 10);
        front.step(now, &inputs(Contactors::default(), 400), &config);
    }

    let mut half = inputs(CLOSED, 100_400);
    half.currents[5..10].fill(Some(raw(200_400)));
    let now = Instant::from_millis(300);
    front.step(now, &half, &config);

    assert_eq!(
        front.measurements().current(now),
        Measured::Valid(Milliamperes::new(157_500))
    );
}

#[test]
fn the_front_bms_loses_the_current_without_a_measurement() {
    let mut front = BmsController::new(Instant::ZERO, Bms::Front);
    front.step(Instant::ZERO, &inputs(CLOSED, 50_000), &Config::default());
    for step in 1..=50 {
        let now = Instant::from_millis(step * 10);
        // The message of another node cannot replace the shunt.
        let mut inputs = Inputs::default();
        inputs.received.string_current = Some(Numbered {
            message: Some(StringCurrent::ZERO),
            counter: AliveCounter::new(step as u8),
        });
        front.step(now, &inputs, &Config::default());
    }

    assert_eq!(
        front.measurements().current(Instant::from_millis(500)),
        Measured::Invalid
    );
}

#[test]
fn the_rear_bms_is_valid_with_every_board_and_the_received_current() {
    let mut rear = BmsController::new(Instant::ZERO, Bms::Rear);
    let now = Instant::from_millis(10);
    let mut inputs = Inputs {
        // It has no shunt, so these mean nothing.
        currents: inputs(CLOSED, 50_000).currents,
        ..Inputs::default()
    };
    inputs.boards = [BoardReading {
        cells: Some([CellVoltage::from_millivolts(3_700).unwrap(); CELLS_PER_BOARD]),
        temperatures: Some([Celsius::from_degrees(20).unwrap(); SENSORS_PER_BOARD]),
    }; BOARDS];
    rear.step(now, &inputs, &Config::default());
    assert_eq!(rear.measurements().freshness(now), Freshness::Invalid);

    inputs.received.string_current = Some(Numbered {
        message: StringCurrent::from_deciamperes(-120),
        counter: AliveCounter::new(0),
    });
    rear.step(now, &inputs, &Config::default());
    assert_eq!(rear.measurements().freshness(now), Freshness::Valid);
    assert_eq!(
        rear.measurements().current(now),
        Measured::Valid(Milliamperes::new(-12_000))
    );
}
