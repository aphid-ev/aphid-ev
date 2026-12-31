//! The torque request with all its parts together.

use can2::Direction;
use ecu_core::{
    Duration, Fraction, Instant, Milliamperes, MillinewtonMetres, Millivolts, OutOfBounds, Speed,
};
use proptest::prelude::*;
use vcm_common::torque::{CREEP_ALLOWANCE, LIMIT_DELAY, STANDSTILL_RPM};
use vcm_control::driver::PedalCalibration;
use vcm_control::speed::Drivetrain;
use vcm_control::torque::battery::{BatteryLimits, Losses};
use vcm_control::torque::driving::{self, DrivingLimits};
use vcm_control::torque::filter::{self, TimeConstants};
use vcm_control::torque::pedal_map::PedalMap;
use vcm_control::torque::regeneration::Regeneration;
use vcm_control::torque::{Drive, TorqueControl, TorqueParameters};

const fn nm(newton_metres: i16) -> MillinewtonMetres {
    MillinewtonMetres::from_newton_metres(newton_metres)
}

const STEP: u32 = 10;
/// About 40 km/h, below every limit of the battery used here.
const CRUISE: i16 = 3_000;

/// A battery that limits nothing below 200 Nm at [`CRUISE`].
const STRONG: BatteryLimits = BatteryLimits {
    voltage: Millivolts::new(360_000),
    discharge: Milliamperes::new(400_000),
    charge: Milliamperes::new(400_000),
};

const fn drive(direction: Direction, percent: u16) -> Drive {
    Drive {
        direction,
        pedal: Fraction::from_percent(percent),
        brake_applied: false,
        motor_rpm: match direction {
            Direction::Reverse => -500,
            _ => CRUISE,
        },
        battery: STRONG,
    }
}

const FULL: Drive = drive(Direction::Drive, 100);
const RELEASED_PEDAL: Drive = drive(Direction::Drive, 0);
const BRAKING: Drive = Drive {
    brake_applied: true,
    ..FULL
};

struct Bench {
    control: TorqueControl,
    parameters: TorqueParameters,
    now: u32,
}

impl Bench {
    fn new(parameters: TorqueParameters) -> Self {
        Self {
            control: TorqueControl::new(),
            parameters,
            now: 0,
        }
    }

    fn step_after(&mut self, millis: u32, drive: Option<Drive>) -> i32 {
        self.now += millis;
        self.control
            .step(
                Instant::from_millis(self.now),
                drive.as_ref(),
                &self.parameters,
                &Drivetrain::default(),
            )
            .get()
    }

    fn step(&mut self, drive: Drive) -> i32 {
        self.step_after(STEP, Some(drive))
    }

    /// The torque after ten seconds.
    fn settle(&mut self, drive: Drive) -> i32 {
        (0..1_000).fold(0, |_, _| self.step(drive))
    }

    /// The time until `reached` holds for the torque.
    fn time_until(&mut self, drive: Drive, reached: impl Fn(i32) -> bool) -> u32 {
        (1..1_000)
            .find(|_| reached(self.step(drive)))
            .map(|steps| steps * STEP)
            .unwrap()
    }
}

/// The torque that the default parameters settle at.
fn settled(drive: Drive) -> i32 {
    Bench::new(TorqueParameters::default()).settle(drive)
}

fn check(parameters: &TorqueParameters) -> Result<(), OutOfBounds> {
    parameters.check(&PedalCalibration::default(), &Drivetrain::default())
}

fn near(torque: i32, newton_metres: f64) -> bool {
    (f64::from(torque) / 1_000.0 - newton_metres).abs() < 0.1
}

/// The rows of the table on the wiki page, and its figure for half pedal.
#[test]
fn the_pedal_map_of_the_wiki_page() {
    // At half of the way from 15 to 100 % the share is 0.6 / 2 + 0.4 / 4.
    for (percent, expected) in [(0, -25.0), (15, 0.0), (100, 150.0)] {
        let torque = settled(drive(Direction::Drive, percent));
        assert!(near(torque, expected), "{percent} % gives {torque}");
    }
    let half = settled(drive(Direction::Drive, 50));
    assert!((47_000..=49_000).contains(&half), "{half}");
    let coasting = settled(Drive {
        pedal: Fraction::from_hundredths_of_percent(750),
        ..FULL
    });
    assert!(near(coasting, -12.5), "{coasting}");
}

#[test]
fn more_pedal_never_gives_less_torque() {
    let torques: Vec<_> = (0..=100)
        .map(|percent| settled(drive(Direction::Drive, percent)))
        .collect();
    assert!(torques.is_sorted());
}

#[test]
fn a_linear_map_has_no_shape() {
    let mut bench = Bench::new(TorqueParameters {
        pedal_map: PedalMap {
            shape: Fraction::ZERO,
            drive_start: Fraction::from_percent(20),
        },
        ..TorqueParameters::default()
    });
    assert!(near(bench.settle(drive(Direction::Drive, 60)), 75.0));
}

#[test]
fn reverse_mirrors_forward_with_its_own_maximum() {
    assert!(near(settled(drive(Direction::Reverse, 100)), -75.0));
    // Fast enough for full regeneration, positive against the motion.
    let rolling = Drive {
        motor_rpm: -1_000,
        ..drive(Direction::Reverse, 0)
    };
    assert!(near(settled(rolling), 25.0));
}

#[test]
fn neutral_gives_no_torque() {
    assert_eq!(settled(drive(Direction::Neutral, 100)), 0);
}

/// 75.1 rpm of the motor for each km/h.
#[test]
fn the_speed_limit_fades_the_driving_torque() {
    for (direction, kmh, expected) in [
        (Direction::Drive, 89, 150.0),
        (Direction::Drive, 95, 75.0),
        (Direction::Drive, 101, 0.0),
        (Direction::Reverse, 14, 75.0),
        (Direction::Reverse, 21, 0.0),
    ] {
        let sign = if direction == Direction::Drive { 1 } else { -1 };
        // The rpm in the middle of a step of 0.1 km/h.
        let rpm = (f64::from(kmh) + 0.05) * 75.104;
        let torque = settled(Drive {
            motor_rpm: rpm as i16 * sign,
            ..drive(direction, 100)
        });
        assert!(near(torque, expected * f64::from(sign)), "{kmh}: {torque}");
    }
}

/// A car that rolls the wrong way fast is not held back by the limit of
/// the direction it should go in.
#[test]
fn the_speed_limit_does_not_act_against_the_selected_direction() {
    let rolling = Drive {
        motor_rpm: -8_000,
        battery: BatteryLimits {
            voltage: Millivolts::new(450_000),
            ..STRONG
        },
        ..FULL
    };
    assert!(near(settled(rolling), 150.0));
}

#[test]
fn the_regeneration_fades_below_10_km_h() {
    for (kmh, expected) in [(11.0, -40.0), (7.5, -20.0), (5.0, 0.0), (1.0, 0.0)] {
        let torque = settled(Drive {
            motor_rpm: ((kmh + 0.05) * 75.104) as i16,
            ..BRAKING
        });
        assert!(near(torque, expected), "{kmh}: {torque}");
    }
}

/// It would accelerate the car there.
#[test]
fn no_regeneration_while_the_car_rolls_against_the_direction() {
    for (direction, motor_rpm) in [
        (Direction::Drive, -1_000),
        (Direction::Drive, 0),
        (Direction::Reverse, 1_000),
    ] {
        for brake_applied in [false, true] {
            let rolling = Drive {
                motor_rpm,
                brake_applied,
                ..drive(direction, 0)
            };
            assert_eq!(settled(rolling), 0);
        }
    }
}

/// The filter must not keep regeneration when the car has stopped.
#[test]
fn a_car_that_stops_has_no_regeneration_in_the_same_step() {
    let mut bench = Bench::new(TorqueParameters::default());
    assert!(near(bench.settle(BRAKING), -40.0));
    let stopped = Drive {
        motor_rpm: 0,
        ..BRAKING
    };
    assert_eq!(bench.step(stopped), 0);
}

#[test]
fn the_brake_gives_regeneration_whatever_the_pedal() {
    for percent in [0, 50, 100] {
        let braking = Drive {
            brake_applied: true,
            ..drive(Direction::Drive, percent)
        };
        assert!(near(settled(braking), -40.0));
    }
}

#[test]
fn the_brake_removes_the_driving_torque_in_the_same_step() {
    let mut bench = Bench::new(TorqueParameters::default());
    assert!(near(bench.settle(FULL), 150.0));
    assert_eq!(bench.step(BRAKING), 0);
    assert!(bench.step(BRAKING) < 0);
}

#[test]
fn a_car_that_does_not_drive_has_no_torque_in_the_same_step() {
    for before in [FULL, BRAKING] {
        let mut bench = Bench::new(TorqueParameters::default());
        assert_ne!(bench.settle(before), 0);
        assert_eq!(bench.step_after(STEP, None), 0);
        // It then grows from zero, and not from where it was.
        assert_eq!(bench.step(before), 0);
        assert!(bench.step(before).abs() < 10_000);
    }
}

/// 95 % after about 0.5 s, three time constants of 170 ms.
#[test]
fn the_torque_grows_in_half_a_second() {
    let mut bench = Bench::new(TorqueParameters::default());
    let time = bench.time_until(FULL, |torque| torque >= 142_500);
    assert!((500..=530).contains(&time), "{time}");
}

/// The monitor trips when the torque has been above its creep allowance
/// for 200 ms with the pedal released. Here with the largest torque and
/// the slowest filter that the bounds accept.
#[test]
fn lifting_off_is_below_the_creep_allowance_within_the_time_of_the_monitor() {
    let mut parameters = TorqueParameters::default();
    parameters.time_constants.falling = filter::FALLING.max;
    parameters.forward.maximum = driving::FORWARD.maximum.max;
    assert_eq!(check(&parameters), Ok(()));
    let mut bench = Bench::new(parameters);
    assert!(near(bench.settle(FULL), 200.0));

    let time = bench.time_until(RELEASED_PEDAL, |torque| torque <= CREEP_ALLOWANCE.get());
    assert!(time <= 160, "{time}");
    // Three steps for the messages and the monitor's own step.
    assert!(time + 3 * STEP < LIMIT_DELAY.as_millis());
}

#[test]
fn a_change_to_regeneration_falls_first_and_then_grows() {
    let mut bench = Bench::new(TorqueParameters::default());
    bench.settle(FULL);
    // From 150 Nm to 2 Nm with 50 ms, then towards -25 Nm with 170 ms.
    let to_zero = bench.time_until(RELEASED_PEDAL, |torque| torque <= 0);
    assert!((200..=230).contains(&to_zero), "{to_zero}");
    let to_most = bench.time_until(RELEASED_PEDAL, |torque| torque <= -23_750);
    assert!((500..=530).contains(&to_most), "{to_most}");
}

/// The same time in steps of another length, or in uneven ones, gives the
/// same torque.
#[test]
fn the_filter_does_not_depend_on_the_period() {
    for (from, to) in [(RELEASED_PEDAL, FULL), (FULL, RELEASED_PEDAL)] {
        let after = |steps: &[u32]| {
            let mut bench = Bench::new(TorqueParameters::default());
            bench.settle(from);
            steps
                .iter()
                .fold(0, |_, &millis| bench.step_after(millis, Some(to)))
        };
        let even = after(&[10; 6]);
        for steps in [&[5; 12][..], &[20; 3][..], &[10, 30, 5, 15][..]] {
            let torque = after(steps);
            assert!((torque - even).abs() < 1_500, "{steps:?}: {torque} {even}");
        }
    }
}

/// P = U * I and P = M * w: 100 A at 360 V are 36 kW, which is 86 Nm at
/// 4000 rpm.
#[test]
fn the_battery_limits_the_torque() {
    let weak = BatteryLimits {
        discharge: Milliamperes::new(105_000),
        charge: Milliamperes::new(30_000),
        ..STRONG
    };
    let fast = Drive {
        motor_rpm: 4_000,
        battery: weak,
        ..FULL
    };
    // 0.8 of it is left for the shaft, after the 5 A of the converter.
    assert!(near(settled(fast), 68.75), "{}", settled(fast));
    let braking = Drive {
        brake_applied: true,
        ..fast
    };
    assert!(near(settled(braking), -25.78), "{}", settled(braking));
}

#[test]
fn a_battery_limit_that_falls_acts_in_the_same_step() {
    let mut bench = Bench::new(TorqueParameters::default());
    bench.settle(FULL);
    let empty = |motor_rpm| Drive {
        motor_rpm,
        battery: BatteryLimits {
            discharge: Milliamperes::new(5_000),
            ..STRONG
        },
        ..FULL
    };
    // No current gives no torque at a standstill either.
    for rpm in [CRUISE, 0] {
        assert_eq!(bench.step(empty(rpm)), 0);
    }

    let mut bench = Bench::new(TorqueParameters::default());
    bench.settle(BRAKING);
    let full = Drive {
        battery: BatteryLimits {
            charge: Milliamperes::ZERO,
            ..STRONG
        },
        ..BRAKING
    };
    assert_eq!(bench.step(full), 0);
}

#[test]
fn a_link_without_voltage_gives_no_torque() {
    let dead = Drive {
        battery: BatteryLimits {
            voltage: Millivolts::ZERO,
            ..STRONG
        },
        ..FULL
    };
    assert_eq!(settled(dead), 0);
}

prop_compose! {
    /// Parameters within their bounds, which may still break a rule.
    fn parameters()(
        [forward, reverse] in [0..=200i16, 0..=200i16],
        [forward_start, forward_end] in [10..=120u16, 10..=120u16],
        [reverse_start, reverse_end] in [5..=30u16, 5..=30u16],
        (drive_start, shape) in (10..=30u16, 0..=100u16),
        [released, braking] in [0..=60i16, 0..=60i16],
        (full, zero) in (5..=20u16, 3..=10u16),
        (growing, falling) in (50..=1_000u32, 10..=50u32),
        (efficiency, dcdc) in (50..=95u16, 0..=20_000i32),
    ) -> TorqueParameters {
        TorqueParameters {
            forward: DrivingLimits {
                maximum: nm(forward),
                limit_start: Speed::from_kmh(forward_start.min(forward_end)),
                limit_end: Speed::from_kmh(forward_start.max(forward_end)),
            },
            reverse: DrivingLimits {
                maximum: nm(reverse),
                limit_start: Speed::from_kmh(reverse_start.min(reverse_end)),
                limit_end: Speed::from_kmh(reverse_start.max(reverse_end)),
            },
            pedal_map: PedalMap {
                drive_start: Fraction::from_percent(drive_start),
                shape: Fraction::from_percent(shape),
            },
            regeneration: Regeneration {
                released: nm(released.min(braking)),
                braking: nm(released.max(braking)),
                full_from: Speed::from_kmh(full),
                zero_below: Speed::from_kmh(zero),
            },
            time_constants: TimeConstants {
                growing: Duration::from_millis(growing),
                falling: Duration::from_millis(falling),
            },
            losses: Losses {
                efficiency: Fraction::from_percent(efficiency),
                dcdc_current: Milliamperes::new(dcdc),
            },
        }
    }
}

prop_compose! {
    fn any_drive()(
        forward in any::<bool>(),
        pedal in 0..=10_000u16,
        brake_applied in any::<bool>(),
        motor_rpm in prop_oneof![-500..=500i16, any::<i16>()],
        (voltage, discharge, charge) in (0..=500_000u32, -1_000..=409_500i32, -1_000..=409_500i32),
    ) -> Drive {
        Drive {
            direction: if forward { Direction::Drive } else { Direction::Reverse },
            pedal: Fraction::from_hundredths_of_percent(pedal),
            brake_applied,
            motor_rpm,
            battery: BatteryLimits {
                voltage: Millivolts::new(voltage),
                discharge: Milliamperes::new(discharge),
                charge: Milliamperes::new(charge),
            },
        }
    }
}

proptest! {
    /// With any accepted parameters and any history, a brake that is
    /// applied leaves only torque against the motion, as the monitor sees
    /// it, and a car that does not drive has none.
    #[test]
    fn no_accelerating_torque_with_the_brake_or_outside_drive(
        parameters in parameters().prop_filter("a rule", |p| check(p).is_ok()),
        steps in proptest::collection::vec(
            (proptest::option::weighted(0.9, any_drive()), 1..=20usize),
            1..40,
        ),
    ) {
        let mut bench = Bench::new(parameters);
        for (drive, repeats) in steps {
            for _ in 0..repeats {
                let torque = bench.step_after(STEP, drive);
                let Some(drive) = drive else {
                    prop_assert_eq!(torque, 0);
                    continue;
                };
                if drive.brake_applied && torque != 0 {
                    prop_assert!(drive.motor_rpm.unsigned_abs() >= STANDSTILL_RPM);
                    prop_assert_ne!(torque > 0, drive.motor_rpm > 0);
                }
                let most = parameters
                    .forward
                    .maximum
                    .max(parameters.reverse.maximum)
                    .max(parameters.regeneration.braking);
                prop_assert!(torque.abs() <= most.get());
            }
        }
    }
}
