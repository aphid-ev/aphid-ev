//! The selected direction and the gear lever that steps it, from the
//! `direction` wiki page.

use crate::inputs::Switches;
use aphid_can::Direction;
use ecu_core::{Bounds, Debounce, Duration, Instant, Speed};

/// How long the lever's switches have to give an impossible reading before it
/// is a fault. While the lever moves, one switch of a pair changes a little
/// before the other.
pub const LEVER_FAULT_TIME: Duration = Duration::from_millis(100);
/// The car counts as stopped below this speed. The lower bound is above zero,
/// because no speed is below zero and D and R could then never be selected.
pub const STANDSTILL_SPEED: Bounds<Speed> = Bounds {
    name: "speed below which the car counts as stopped",
    min: Speed::from_deci_kmh(10),
    max: Speed::from_deci_kmh(50),
    default: Speed::from_deci_kmh(30),
};
/// D and R are never accepted at this speed of the motor or above it, in
/// either direction and whatever the parameters say. The supervisor does not know
/// the parameters, and takes a change between D and R above 500 rpm as a fault
/// of the main application.
pub const HIGHEST_STANDSTILL_RPM: i16 = 400;

/// Where the gear lever is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lever {
    Rest,
    TowardDrive,
    TowardReverse,
}

impl Lever {
    /// The position the switches give, or `None` when it is impossible: the
    /// two switches of a pair agree, or the lever is moved both ways.
    fn read(switches: &Switches) -> Option<Self> {
        let drive = Self::is_moved(switches.d1, switches.d2)?;
        let reverse = Self::is_moved(switches.r1, switches.r2)?;
        match (drive, reverse) {
            (false, false) => Some(Self::Rest),
            (true, false) => Some(Self::TowardDrive),
            (false, true) => Some(Self::TowardReverse),
            (true, true) => None,
        }
    }

    /// What one pair says: switch 1 closes and switch 2 opens when the lever
    /// is moved that way.
    fn is_moved(switch1: bool, switch2: bool) -> Option<bool> {
        (switch1 != switch2).then_some(switch1)
    }
}

/// What decides whether a direction is accepted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShiftConditions {
    /// The car is in ready mode or drives.
    pub ready: bool,
    pub brake_applied: bool,
    /// The speed of the car, either way. `None` when the inverter has not
    /// reported a valid motor speed lately.
    pub speed: Option<Speed>,
    /// A charge cable is plugged in.
    pub cable: bool,
}

impl ShiftConditions {
    /// Whether a step into D or R is accepted. The car is stopped below
    /// `standstill`. A car whose speed is not known may be moving, so it does
    /// not count as stopped.
    ///
    /// A cable only refuses the step. A car that already drives keeps its
    /// direction, because a wire shorted to ground reads as a cable too.
    fn accept_direction(&self, standstill: Speed) -> bool {
        let stopped = self.speed.is_some_and(|speed| speed < standstill);
        self.ready && self.brake_applied && stopped && !self.cable
    }
}

/// Steps the direction between R, N and D.
///
/// Each move of the lever is one step, accepted or refused when the lever
/// moves. A refused step is not remembered, so pressing the brake with the
/// lever held does not select a direction.
#[derive(Debug, Clone)]
pub struct DirectionSelector {
    direction: Direction,
    /// The lever has been at rest since the last step.
    centred: bool,
    implausible: Debounce,
}

impl DirectionSelector {
    /// Starts in N. The lever has to be seen at rest before a step counts.
    pub const fn new() -> Self {
        Self {
            direction: Direction::Neutral,
            centred: false,
            implausible: Debounce::new(false, LEVER_FAULT_TIME, Duration::ZERO),
        }
    }

    /// Runs one step and returns the selected direction. `standstill` is the
    /// parameter with the bounds in [`STANDSTILL_SPEED`].
    pub fn step(
        &mut self,
        now: Instant,
        switches: &Switches,
        conditions: &ShiftConditions,
        standstill: Speed,
    ) -> Direction {
        let lever = self.moved(now, switches);
        let accepted = conditions.accept_direction(standstill);
        self.direction = match (self.direction, lever) {
            _ if !conditions.ready => Direction::Neutral,
            (Direction::Reverse, Some(Lever::TowardDrive))
            | (Direction::Drive, Some(Lever::TowardReverse)) => Direction::Neutral,
            (Direction::Neutral, Some(Lever::TowardDrive)) if accepted => Direction::Drive,
            (Direction::Neutral, Some(Lever::TowardReverse)) if accepted => Direction::Reverse,
            (direction, _) => direction,
        };
        self.direction
    }

    /// Whether the lever's switches have given an impossible reading for
    /// [`LEVER_FAULT_TIME`], as of the last step.
    pub const fn lever_fault(&self) -> bool {
        self.implausible.output()
    }

    /// The way the lever has just moved, once for each move from rest.
    ///
    /// The switches need no debouncing. A contact that bounces gives an
    /// impossible reading and not the lever at rest, which takes both
    /// switches of the pair.
    fn moved(&mut self, now: Instant, switches: &Switches) -> Option<Lever> {
        let lever = Lever::read(switches);
        let fault = self.implausible.update(now, lever.is_none());
        match lever {
            Some(Lever::Rest) => {
                self.centred = true;
                None
            }
            Some(moved) => core::mem::take(&mut self.centred).then_some(moved),
            None => {
                // After a fault the lever counts again from rest.
                self.centred &= !fault;
                None
            }
        }
    }
}

impl Default for DirectionSelector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The levels of D1, D2, R1 and R2.
    const fn lever(d1: bool, d2: bool, r1: bool, r2: bool) -> [bool; 4] {
        [d1, d2, r1, r2]
    }

    const REST: [bool; 4] = lever(false, true, false, true);
    const PULL: [bool; 4] = lever(true, false, false, true);
    const PUSH: [bool; 4] = lever(false, true, true, false);
    /// Between rest and either end: the normally closed switch has opened.
    const PULLING: [bool; 4] = lever(false, false, false, true);

    const STOPPED: ShiftConditions = ShiftConditions {
        ready: true,
        brake_applied: true,
        speed: Some(Speed::ZERO),
        cable: false,
    };
    const DRIVING: ShiftConditions = ShiftConditions {
        ready: true,
        brake_applied: false,
        speed: Some(Speed::from_deci_kmh(400)),
        cable: false,
    };

    const STANDSTILL: Speed = STANDSTILL_SPEED.default;

    struct Bench {
        selector: DirectionSelector,
        standstill: Speed,
        now: u32,
    }

    impl Bench {
        fn new() -> Self {
            let mut bench = Self {
                selector: DirectionSelector::new(),
                standstill: STANDSTILL,
                now: 0,
            };
            bench.step(REST, STOPPED);
            bench
        }

        /// A car with `direction` selected and the lever at rest.
        fn with(direction: Direction) -> Self {
            let mut bench = Self::new();
            match direction {
                Direction::Neutral => {}
                Direction::Drive => {
                    bench.shift(PULL, STOPPED);
                }
                Direction::Reverse => {
                    bench.shift(PUSH, STOPPED);
                }
            }
            assert_eq!(bench.selector.direction, direction);
            bench
        }

        fn step(&mut self, [d1, d2, r1, r2]: [bool; 4], conditions: ShiftConditions) -> Direction {
            let switches = Switches {
                d1,
                d2,
                r1,
                r2,
                ..Switches::default()
            };
            self.now += 10;
            let now = Instant::from_millis(self.now);
            self.selector
                .step(now, &switches, &conditions, self.standstill)
        }

        /// Moves the lever and lets it spring back.
        fn shift(&mut self, lever: [bool; 4], conditions: ShiftConditions) -> Direction {
            self.step(lever, conditions);
            self.step(REST, conditions)
        }
    }

    #[test]
    fn it_starts_in_neutral() {
        assert_eq!(Bench::new().selector.direction, Direction::Neutral);
    }

    #[test]
    fn a_pull_steps_toward_d_and_a_push_toward_r() {
        let mut bench = Bench::with(Direction::Neutral);
        assert_eq!(bench.shift(PULL, STOPPED), Direction::Drive);
        assert_eq!(bench.shift(PULL, STOPPED), Direction::Drive);
        assert_eq!(bench.shift(PUSH, STOPPED), Direction::Neutral);
        assert_eq!(bench.shift(PUSH, STOPPED), Direction::Reverse);
        assert_eq!(bench.shift(PUSH, STOPPED), Direction::Reverse);
        assert_eq!(bench.shift(PULL, STOPPED), Direction::Neutral);
    }

    #[test]
    fn neutral_is_accepted_at_any_speed_without_the_brake() {
        let unknown_speed = ShiftConditions {
            speed: None,
            ..DRIVING
        };
        let with_cable = ShiftConditions {
            cable: true,
            ..DRIVING
        };
        for conditions in [DRIVING, unknown_speed, with_cable] {
            for (from, lever) in [(Direction::Drive, PUSH), (Direction::Reverse, PULL)] {
                let mut bench = Bench::with(from);
                assert_eq!(bench.shift(lever, conditions), Direction::Neutral);
            }
        }
    }

    #[test]
    fn a_direction_needs_ready_mode_the_brake_a_stopped_car_and_no_cable() {
        let refused = [
            ShiftConditions {
                ready: false,
                ..STOPPED
            },
            ShiftConditions {
                brake_applied: false,
                ..STOPPED
            },
            ShiftConditions {
                speed: Some(STANDSTILL),
                ..STOPPED
            },
            ShiftConditions {
                speed: None,
                ..STOPPED
            },
            ShiftConditions {
                cable: true,
                ..STOPPED
            },
        ];
        for lever in [PULL, PUSH] {
            for conditions in refused {
                let mut bench = Bench::new();
                assert_eq!(
                    bench.shift(lever, conditions),
                    Direction::Neutral,
                    "{conditions:?}"
                );
            }
            let rolling = ShiftConditions {
                speed: Some(Speed::from_deci_kmh(29)),
                ..STOPPED
            };
            assert_ne!(Bench::new().shift(lever, rolling), Direction::Neutral);
        }
    }

    #[test]
    fn the_parameter_sets_the_speed_that_counts_as_stopped() {
        let rolling = ShiftConditions {
            speed: Some(Speed::from_deci_kmh(20)),
            ..STOPPED
        };
        for (standstill, expected) in [(20, Direction::Neutral), (21, Direction::Drive)] {
            let mut bench = Bench::new();
            bench.standstill = Speed::from_deci_kmh(standstill);
            assert_eq!(bench.shift(PULL, rolling), expected);
        }
    }

    #[test]
    fn a_held_lever_is_one_step() {
        let mut bench = Bench::with(Direction::Drive);
        for _ in 0..200 {
            assert_eq!(bench.step(PUSH, STOPPED), Direction::Neutral);
        }
        bench.step(REST, STOPPED);
        assert_eq!(bench.step(PUSH, STOPPED), Direction::Reverse);
    }

    #[test]
    fn a_refused_step_is_not_remembered() {
        let without_brake = ShiftConditions {
            brake_applied: false,
            ..STOPPED
        };
        let mut bench = Bench::new();
        bench.step(PULL, without_brake);
        assert_eq!(bench.step(PULL, STOPPED), Direction::Neutral);
        bench.step(REST, STOPPED);
        assert_eq!(bench.step(PULL, STOPPED), Direction::Drive);
    }

    #[test]
    fn a_lever_that_is_held_at_the_start_does_not_count() {
        let mut bench = Bench {
            selector: DirectionSelector::new(),
            standstill: STANDSTILL,
            now: 0,
        };
        assert_eq!(bench.step(PULL, STOPPED), Direction::Neutral);
        assert_eq!(bench.shift(PULL, STOPPED), Direction::Neutral);
        assert_eq!(bench.shift(PULL, STOPPED), Direction::Drive);
    }

    #[test]
    fn leaving_ready_mode_selects_neutral() {
        let mut bench = Bench::with(Direction::Drive);
        let not_ready = ShiftConditions {
            ready: false,
            ..DRIVING
        };
        assert_eq!(bench.step(REST, not_ready), Direction::Neutral);
        assert_eq!(bench.step(REST, STOPPED), Direction::Neutral);
    }

    /// Either contact of the pair bounces, on the way out and back.
    #[test]
    fn a_bouncing_switch_is_one_step() {
        let mut bench = Bench::with(Direction::Reverse);
        for lever in [REST, PULLING, REST, PULLING, PULL, PULLING, PULL] {
            bench.step(lever, STOPPED);
        }
        assert_eq!(bench.selector.direction, Direction::Neutral);
        for lever in [PULLING, PULL, PULLING, REST, PULLING, REST] {
            bench.step(lever, STOPPED);
        }
        assert_eq!(bench.selector.direction, Direction::Neutral);
        assert!(!bench.selector.lever_fault());
    }

    /// Both fault rows of the wiki page for each pair, and a lever that is
    /// moved both ways.
    #[test]
    fn an_impossible_reading_is_a_fault_after_100_ms() {
        let impossible = [
            lever(false, false, false, true),
            lever(true, true, false, true),
            lever(false, true, false, false),
            lever(false, true, true, true),
            lever(false, false, false, false),
            lever(true, false, true, false),
        ];
        for reading in impossible {
            let mut bench = Bench::with(Direction::Drive);
            for _ in 0..10 {
                bench.step(reading, DRIVING);
                assert!(!bench.selector.lever_fault(), "{reading:?}");
            }
            assert_eq!(bench.step(reading, DRIVING), Direction::Drive);
            assert!(bench.selector.lever_fault(), "{reading:?}");
        }
    }

    #[test]
    fn a_good_reading_is_no_fault() {
        for reading in [REST, PULL, PUSH] {
            let mut bench = Bench::new();
            for _ in 0..200 {
                bench.step(reading, STOPPED);
            }
            assert!(!bench.selector.lever_fault());
        }
    }

    #[test]
    fn after_a_fault_the_lever_counts_again_from_rest() {
        let mut bench = Bench::with(Direction::Drive);
        for _ in 0..20 {
            bench.step(PULLING, STOPPED);
        }
        assert_eq!(bench.step(PUSH, STOPPED), Direction::Drive);
        assert!(!bench.selector.lever_fault());
        bench.step(REST, STOPPED);
        assert_eq!(bench.step(PUSH, STOPPED), Direction::Neutral);
    }

    proptest! {
        /// Whatever the switches do, D and R are entered only from N and only
        /// while the conditions allow it.
        #[test]
        fn a_direction_is_never_entered_against_the_rules(
            steps in proptest::collection::vec(
                (any::<[bool; 4]>(), any::<[bool; 3]>(), proptest::option::of(0..60u16)),
                1..100,
            ),
        ) {
            let mut bench = Bench::new();
            for (lever, [ready, brake_applied, cable], speed) in steps {
                let speed = speed.map(Speed::from_deci_kmh);
                let conditions = ShiftConditions { ready, brake_applied, speed, cable };
                let before = bench.selector.direction;
                let after = bench.step(lever, conditions);
                if after != before && after != Direction::Neutral {
                    prop_assert_eq!(before, Direction::Neutral);
                    prop_assert!(ready && brake_applied && !cable);
                    prop_assert!(speed.is_some_and(|speed| speed < STANDSTILL));
                }
                prop_assert!(ready || after == Direction::Neutral);
            }
        }
    }
}
