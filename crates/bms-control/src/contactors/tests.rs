use super::*;
use can2::{AliveCounter, RearContactors};

const fn voltages(stack: u32, output: u32) -> PackVoltages {
    PackVoltages {
        stack: Some(Millivolts::new(stack)),
        output: Some(Millivolts::new(output)),
    }
}

/// Everything that a BMS needs to follow and to close, after a precharge.
const VALID: Conditions = Conditions {
    safe_power: true,
    measurements: Freshness::Valid,
    voltages: voltages(200_000, 195_000),
    trip: None,
};
const OPEN: ContactorCommand = ContactorCommand {
    front: Contactors::OPEN,
    rear: RearContactors {
        negative: false,
        positive: false,
    },
    fault_clear: false,
    balance_to: None,
};
const CLEAR: ContactorCommand = ContactorCommand {
    fault_clear: true,
    ..OPEN
};
/// Every bit set, also precharge.
const CLOSE: ContactorCommand = ContactorCommand {
    front: Contactors {
        negative: true,
        positive: true,
        precharge: true,
    },
    rear: RearContactors {
        negative: true,
        positive: true,
    },
    ..OPEN
};

const FOLLOWING: BmsState = BmsState::Following;
const STARTED: BmsState = BmsState::Blocked(BlockReason::Started);
const COMMAND_LOST: BmsState = BmsState::Blocked(BlockReason::CommandLost);
const NOT_PRECHARGED: BmsState = BmsState::Blocked(BlockReason::NotPrecharged);
const SAFE_POWER_LOST: BmsState = BmsState::Blocked(BlockReason::SafePowerLost);
const TOO_HIGH: BmsState = BmsState::Tripped(TripReason::CellVoltageHigh);

/// Steps one BMS every 10 ms, with a new alive counter for each command.
struct Bench {
    now: Instant,
    counter: AliveCounter,
    control: ContactorControl,
}

impl Bench {
    fn new(bms: Bms) -> Self {
        Self {
            now: Instant::ZERO,
            counter: AliveCounter::default(),
            control: ContactorControl::new(Instant::ZERO, bms),
        }
    }

    /// A BMS that has been released, and has every output open.
    fn following(bms: Bms) -> Self {
        let mut bench = Self::new(bms);
        assert_eq!(bench.step(OPEN, VALID), FOLLOWING);
        bench
    }

    /// A front BMS that has tripped with its outputs closed.
    fn tripped() -> Self {
        let mut bench = Self::following(Bms::Front);
        bench.step(CLOSE, VALID);
        let trip = Conditions {
            trip: Some(TripReason::CellVoltageHigh),
            ..VALID
        };
        assert_eq!(bench.step(CLOSE, trip), TOO_HIGH);
        bench
    }

    fn step(&mut self, command: ContactorCommand, conditions: Conditions) -> BmsState {
        self.counter = self.counter.next();
        self.repeat(command, conditions)
    }

    /// The command comes with the alive counter of the one before it.
    fn repeat(&mut self, command: ContactorCommand, conditions: Conditions) -> BmsState {
        let command = Numbered {
            message: command,
            counter: self.counter,
        };
        self.receive(Some(command), conditions)
    }

    fn silence(&mut self, conditions: Conditions) -> BmsState {
        self.receive(None, conditions)
    }

    fn receive(
        &mut self,
        command: Option<Numbered<ContactorCommand>>,
        conditions: Conditions,
    ) -> BmsState {
        self.now = self.now + Duration::from_millis(10);
        let outputs = self.control.step(self.now, command, conditions);

        let state = self.control.state();
        assert_eq!(outputs, self.control.outputs());
        assert!(state == FOLLOWING || outputs.is_open());
        state
    }
}

#[test]
fn it_starts_blocked_and_open() {
    for bms in [Bms::Front, Bms::Rear] {
        let control = ContactorControl::new(Instant::ZERO, bms);
        assert_eq!(control.state(), STARTED);
        assert!(control.outputs().is_open());
    }
}

#[test]
fn a_blocked_bms_ignores_every_close() {
    let mut bench = Bench::new(Bms::Front);
    for _ in 0..100 {
        assert_eq!(bench.step(CLOSE, VALID), STARTED);
    }
}

#[test]
fn an_open_command_releases_the_block() {
    let mut bench = Bench::following(Bms::Front);
    bench.step(CLOSE, VALID);
    assert_eq!(bench.control.outputs(), CLOSE.front);
}

/// A command that still closes the other pack is in the middle of a
/// sequence.
#[test]
fn only_a_command_that_opens_both_packs_releases() {
    let rear_closed = ContactorCommand {
        front: Contactors::OPEN,
        ..CLOSE
    };
    let front_closed = ContactorCommand {
        rear: RearContactors::default(),
        ..CLOSE
    };

    for (bms, command) in [(Bms::Front, rear_closed), (Bms::Rear, front_closed)] {
        let mut bench = Bench::new(bms);
        assert_eq!(bench.step(command, VALID), STARTED);
        assert_eq!(bench.step(OPEN, VALID), FOLLOWING);
    }
}

#[test]
fn a_block_holds_until_the_measurements_are_valid() {
    let mut bench = Bench::new(Bms::Front);
    for measurements in [Freshness::Invalid, Freshness::Stale] {
        let conditions = Conditions {
            measurements,
            ..VALID
        };
        assert_eq!(bench.step(OPEN, conditions), STARTED);
    }
    assert_eq!(bench.step(OPEN, VALID), FOLLOWING);
}

/// Otherwise the BMS would close when its measurements became valid, in
/// whatever step the VCM then was.
#[test]
fn an_open_command_from_before_the_valid_measurements_does_not_release() {
    let invalid = Conditions {
        measurements: Freshness::Invalid,
        ..VALID
    };
    let mut bench = Bench::new(Bms::Front);
    bench.step(OPEN, invalid);

    assert_eq!(bench.silence(VALID), STARTED);
    assert_eq!(bench.repeat(OPEN, VALID), STARTED);
    assert_eq!(bench.step(CLOSE, VALID), STARTED);
}

#[test]
fn each_bms_drives_its_own_outputs() {
    let command = ContactorCommand {
        front: Contactors {
            negative: true,
            precharge: true,
            ..Contactors::OPEN
        },
        rear: RearContactors {
            positive: true,
            ..RearContactors::default()
        },
        ..OPEN
    };
    for (bms, expected) in [
        (Bms::Front, command.front),
        (Bms::Rear, command.rear.into()),
    ] {
        let mut bench = Bench::following(bms);
        bench.step(command, VALID);
        assert_eq!(bench.control.outputs(), expected);
        // The outputs hold between two commands.
        bench.silence(VALID);
        assert_eq!(bench.control.outputs(), expected);
    }
}

#[test]
fn the_rear_bms_never_drives_a_precharge_output() {
    let mut bench = Bench::following(Bms::Rear);
    bench.step(CLOSE, VALID);
    assert_eq!(
        bench.control.outputs(),
        Contactors {
            negative: true,
            positive: true,
            precharge: false,
        }
    );
}

#[test]
fn a_command_lost_for_100_ms_blocks() {
    let mut bench = Bench::following(Bms::Front);
    bench.step(CLOSE, VALID);
    for _ in 0..9 {
        assert_eq!(bench.silence(VALID), FOLLOWING);
        assert_eq!(bench.control.outputs(), CLOSE.front);
    }

    assert_eq!(bench.silence(VALID), COMMAND_LOST);
    assert_eq!(bench.step(CLOSE, VALID), COMMAND_LOST);
    assert_eq!(bench.step(OPEN, VALID), FOLLOWING);
}

#[test]
fn a_command_is_lost_with_every_output_open_too() {
    let mut bench = Bench::following(Bms::Front);
    for _ in 0..9 {
        assert_eq!(bench.silence(VALID), FOLLOWING);
    }
    assert_eq!(bench.silence(VALID), COMMAND_LOST);
}

#[test]
fn a_repeated_command_counts_as_missing() {
    let mut bench = Bench::following(Bms::Front);
    bench.step(CLOSE, VALID);
    for _ in 0..9 {
        assert_eq!(bench.repeat(CLOSE, VALID), FOLLOWING);
    }
    assert_eq!(bench.repeat(CLOSE, VALID), COMMAND_LOST);
    assert_eq!(bench.repeat(OPEN, VALID), COMMAND_LOST);
}

#[test]
fn a_lost_safe_power_blocks_while_an_output_is_on() {
    let without = Conditions {
        safe_power: false,
        ..VALID
    };
    let mut bench = Bench::following(Bms::Front);
    bench.step(CLOSE, VALID);

    assert_eq!(bench.silence(without), SAFE_POWER_LOST);
    // Its return does not close the contactors again.
    assert_eq!(bench.step(CLOSE, VALID), SAFE_POWER_LOST);
    assert_eq!(bench.step(OPEN, VALID), FOLLOWING);
    // The same with a new command in the step.
    bench.step(CLOSE, VALID);
    assert_eq!(bench.step(CLOSE, without), SAFE_POWER_LOST);
}

/// The normal state before the VCM enables safe power and after an open.
#[test]
fn a_bms_with_every_output_open_needs_no_safe_power() {
    let without = Conditions {
        safe_power: false,
        ..VALID
    };
    let mut bench = Bench::new(Bms::Front);
    assert_eq!(bench.step(OPEN, without), FOLLOWING);
    bench.step(CLOSE, VALID);
    // The open and the loss are seen in the same step.
    assert_eq!(bench.step(OPEN, without), FOLLOWING);
}

/// The open request handles these. The trip limits do not need them.
#[test]
fn stale_measurements_do_not_open_the_contactors() {
    let mut bench = Bench::following(Bms::Front);
    for measurements in [Freshness::Stale, Freshness::Invalid] {
        let conditions = Conditions {
            measurements,
            ..VALID
        };
        assert_eq!(bench.step(CLOSE, conditions), FOLLOWING);
        assert_eq!(bench.control.outputs(), CLOSE.front);
    }
}

#[test]
fn a_trip_holds_until_the_fault_clear() {
    let mut bench = Bench::tripped();
    assert_eq!(bench.step(OPEN, VALID), TOO_HIGH);
    assert_eq!(bench.step(CLOSE, VALID), TOO_HIGH);
    let clear_and_close = ContactorCommand {
        fault_clear: true,
        ..CLOSE
    };
    assert_eq!(bench.step(clear_and_close, VALID), TOO_HIGH);
    assert_eq!(bench.step(CLEAR, VALID), FOLLOWING);
}

#[test]
fn a_trip_holds_while_its_cause_is_there_or_not_known() {
    let mut bench = Bench::tripped();
    let present = Conditions {
        trip: Some(TripReason::CurrentHigh),
        ..VALID
    };
    let stale = Conditions {
        measurements: Freshness::Stale,
        ..VALID
    };
    // It keeps its first reason.
    assert_eq!(bench.step(CLEAR, present), TOO_HIGH);
    assert_eq!(bench.step(CLEAR, stale), TOO_HIGH);
    assert_eq!(bench.step(CLEAR, VALID), FOLLOWING);
}

#[test]
fn a_trip_stays_when_the_command_or_safe_power_is_lost() {
    let mut bench = Bench::tripped();
    let without = Conditions {
        safe_power: false,
        ..VALID
    };
    for _ in 0..20 {
        assert_eq!(bench.silence(without), TOO_HIGH);
    }
}

#[test]
fn a_blocked_bms_trips_too() {
    let mut bench = Bench::new(Bms::Front);
    let trip = Conditions {
        trip: Some(TripReason::CellVoltageHigh),
        ..VALID
    };
    assert_eq!(bench.step(OPEN, trip), TOO_HIGH);
    // The way out of a block is not the way out of a trip.
    assert_eq!(bench.step(OPEN, VALID), TOO_HIGH);
}

#[test]
fn the_command_times_out_across_the_wrap_of_the_clock() {
    let mut bench = Bench::new(Bms::Front);
    bench.now = Instant::from_millis(u32::MAX - 50);
    bench.step(OPEN, VALID);
    bench.step(CLOSE, VALID);
    for _ in 0..9 {
        assert_eq!(bench.silence(VALID), FOLLOWING);
    }
    assert_eq!(bench.silence(VALID), COMMAND_LOST);
}

/// The commands of a close, from the weld checks to the end of the
/// precharge, with the voltage at the output of the front pack.
#[test]
fn a_front_bms_closes_after_the_precharge() {
    let front = |negative, positive, precharge| ContactorCommand {
        front: Contactors {
            negative,
            positive,
            precharge,
        },
        ..OPEN
    };
    let mut bench = Bench::following(Bms::Front);
    for (command, output) in [
        (front(true, false, false), 0),
        (front(false, true, false), 0),
        (front(true, false, false), 0),
        (front(true, false, true), 0),
        (front(true, false, true), 150_000),
        (front(true, true, true), 191_000),
        (front(true, true, false), 199_000),
    ] {
        let conditions = Conditions {
            voltages: voltages(200_000, output),
            ..VALID
        };
        assert_eq!(bench.step(command, conditions), FOLLOWING);
        assert_eq!(bench.control.outputs(), command.front);
    }
}

#[test]
fn a_front_bms_does_not_close_without_precharge() {
    let unknown = |stack, output| PackVoltages { stack, output };
    let known = Some(Millivolts::new(200_000));
    let one_closed = ContactorCommand {
        front: Contactors {
            negative: true,
            precharge: true,
            ..Contactors::OPEN
        },
        ..OPEN
    };

    for before in [OPEN, one_closed] {
        for (voltages, expected) in [
            (voltages(200_000, 0), NOT_PRECHARGED),
            (voltages(200_000, 179_999), NOT_PRECHARGED),
            (voltages(200_000, 180_000), FOLLOWING),
            (voltages(200_000, 220_000), FOLLOWING),
            (voltages(200_000, 220_001), NOT_PRECHARGED),
            (unknown(known, None), NOT_PRECHARGED),
            (unknown(None, known), NOT_PRECHARGED),
            (unknown(None, None), NOT_PRECHARGED),
        ] {
            let conditions = Conditions { voltages, ..VALID };
            let mut bench = Bench::following(Bms::Front);
            bench.step(before, conditions);

            assert_eq!(bench.step(CLOSE, conditions), expected, "{voltages:?}");
            assert_eq!(bench.control.outputs().is_open(), expected != FOLLOWING);
        }
    }
}

/// A precharge that completes later does not close the pack by itself.
#[test]
fn a_block_without_precharge_needs_an_open_command() {
    let mut bench = Bench::following(Bms::Front);
    let empty = Conditions {
        voltages: voltages(200_000, 0),
        ..VALID
    };
    assert_eq!(bench.step(CLOSE, empty), NOT_PRECHARGED);
    assert_eq!(bench.step(CLOSE, VALID), NOT_PRECHARGED);
    assert_eq!(bench.step(OPEN, empty), FOLLOWING);
}

#[test]
fn a_closed_front_pack_does_not_need_the_voltages() {
    let mut bench = Bench::following(Bms::Front);
    bench.step(CLOSE, VALID);
    for voltages in [voltages(200_000, 0), PackVoltages::default()] {
        let conditions = Conditions { voltages, ..VALID };
        assert_eq!(bench.step(CLOSE, conditions), FOLLOWING);
        assert_eq!(bench.control.outputs(), CLOSE.front);
    }
}

/// The front pack is open then, so the output of the rear one reads 0 V.
#[test]
fn the_rear_bms_closes_without_precharge() {
    for voltages in [voltages(200_000, 0), PackVoltages::default()] {
        let conditions = Conditions { voltages, ..VALID };
        let mut bench = Bench::following(Bms::Rear);
        assert_eq!(bench.step(CLOSE, conditions), FOLLOWING);
        assert!(bench.control.outputs().is_closed());
    }
}

#[test]
fn a_lost_safe_power_comes_before_the_precharge() {
    let neither = Conditions {
        safe_power: false,
        voltages: PackVoltages::default(),
        ..VALID
    };
    let mut bench = Bench::following(Bms::Front);
    assert_eq!(bench.step(CLOSE, neither), SAFE_POWER_LOST);
}
