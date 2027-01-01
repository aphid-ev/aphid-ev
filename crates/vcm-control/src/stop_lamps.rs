//! When the stop lamps are on, from the `main-firmware` wiki page under "Stop
//! lamps": with a brake applied, and while the regeneration slows the car
//! down by itself.

use aphid_can::Direction;
use ecu_core::{Acceleration, Bounds, Duration, Instant, MillinewtonMetres, OutOfBounds};

use crate::speed::Drivetrain;

/// The lamps are off while the car slows down by less than this without the
/// brake pedal.
pub const DECELERATION: Bounds<Acceleration> = Bounds {
    name: "deceleration below which the stop lamps are off",
    min: Acceleration::from_millimetres_per_second_squared(300),
    max: Acceleration::from_millimetres_per_second_squared(1_200),
    default: Acceleration::from_millimetres_per_second_squared(700),
};
pub const MEASURING_TIME: Bounds<Duration> = Bounds {
    name: "time over which the deceleration is measured",
    min: Duration::from_millis(100),
    max: Duration::from_millis(1_000),
    default: Duration::from_millis(300),
};

/// How far above [`DECELERATION`] the lamps come on, so that they do not
/// flicker.
const HYSTERESIS: Acceleration = Acceleration::from_millimetres_per_second_squared(100);
/// The car only coasts with a regeneration up to this.
const COASTING: MillinewtonMetres = MillinewtonMetres::from_newton_metres(5);

/// The parameters of the stop lamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StopLampParameters {
    /// See [`DECELERATION`].
    pub deceleration: Acceleration,
    /// See [`MEASURING_TIME`].
    pub measuring_time: Duration,
}

impl StopLampParameters {
    /// Checks both values against their bounds.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        DECELERATION.check(self.deceleration)?;
        MEASURING_TIME.check(self.measuring_time)?;
        Ok(())
    }
}

impl Default for StopLampParameters {
    fn default() -> Self {
        Self {
            deceleration: DECELERATION.default,
            measuring_time: MEASURING_TIME.default,
        }
    }
}

/// What the stop lamps depend on in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Braking {
    pub brake_applied: bool,
    pub direction: Direction,
    /// The torque that is requested, positive forward.
    pub torque: MillinewtonMetres,
    /// `None` while the speed of the motor is not known.
    pub motor_rpm: Option<i16>,
}

impl Braking {
    /// Whether the motor brakes the car, and not only lets it coast.
    fn is_regenerating(&self) -> bool {
        match self.direction {
            Direction::Drive => self.torque < -COASTING,
            Direction::Reverse => self.torque > COASTING,
            Direction::Neutral => false,
        }
    }
}

/// The speed of the motor at one moment, whichever way it turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sample {
    at: Instant,
    rpm: u16,
}

/// The parts of the measuring time between two samples.
const PARTS: u32 = 10;

/// Differentiates the speed of the motor: its change over the measuring time,
/// divided by that time.
#[derive(Debug, Clone)]
struct SpeedChange {
    /// The oldest first.
    samples: [Option<Sample>; PARTS as usize + 1],
}

impl SpeedChange {
    const fn new() -> Self {
        Self {
            samples: [None; PARTS as usize + 1],
        }
    }

    /// Adds the speed at `now`, once a part of `time` has passed since the
    /// last sample. Without a speed the measurement starts again.
    fn record(&mut self, now: Instant, motor_rpm: Option<i16>, time: Duration) {
        let Some(rpm) = motor_rpm else {
            *self = Self::new();
            return;
        };
        let part = Duration::from_millis(time.as_millis() / PARTS);
        let [.., newest] = &self.samples;
        if newest.is_none_or(|newest| now - newest.at >= part) {
            self.samples.rotate_left(1);
            let [.., newest] = &mut self.samples;
            *newest = Some(Sample {
                at: now,
                rpm: rpm.unsigned_abs(),
            });
        }
    }

    /// How fast the car slows down, negative while it speeds up. `None` until
    /// the samples cover the measuring time.
    fn deceleration(&self, drivetrain: &Drivetrain) -> Option<Acceleration> {
        let [Some(oldest), .., Some(newest)] = &self.samples else {
            return None;
        };
        let lost = i32::from(oldest.rpm) - i32::from(newest.rpm);
        Some(drivetrain.acceleration(lost, newest.at - oldest.at))
    }
}

/// The stop lamps.
#[derive(Debug, Clone)]
pub struct StopLamps {
    speed: SpeedChange,
    /// They are on because the car slows down.
    slowing: bool,
}

impl StopLamps {
    pub const fn new() -> Self {
        Self {
            speed: SpeedChange::new(),
            slowing: false,
        }
    }

    /// Runs one step and returns whether the lamps are on.
    pub fn step(
        &mut self,
        now: Instant,
        braking: &Braking,
        parameters: &StopLampParameters,
        drivetrain: &Drivetrain,
    ) -> bool {
        self.speed
            .record(now, braking.motor_rpm, parameters.measuring_time);
        let limit = if self.slowing {
            parameters.deceleration
        } else {
            parameters.deceleration + HYSTERESIS
        };
        let slows = self
            .speed
            .deceleration(drivetrain)
            .is_some_and(|deceleration| deceleration >= limit);
        self.slowing = slows && braking.is_regenerating();
        braking.brake_applied || self.slowing
    }
}

impl Default for StopLamps {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGENERATION: MillinewtonMetres = MillinewtonMetres::from_newton_metres(-25);

    /// A car that rolls, with a step every 10 ms.
    struct Bench {
        lamps: StopLamps,
        parameters: StopLampParameters,
        braking: Braking,
        now: u32,
        /// In thousandths of an rpm.
        speed: i64,
    }

    impl Bench {
        /// A car in D at about 80 km/h with regeneration.
        fn new() -> Self {
            Self {
                lamps: StopLamps::new(),
                parameters: StopLampParameters::default(),
                braking: Braking {
                    brake_applied: false,
                    direction: Direction::Drive,
                    torque: REGENERATION,
                    motor_rpm: Some(6_000),
                },
                // The clock wraps soon after the start.
                now: u32::MAX - 500,
                speed: 6_000_000,
            }
        }

        /// One step in which the car slows down by `mm_per_s2`. With the
        /// default drivetrain 1 m/s is 270.4 rpm.
        fn step(&mut self, mm_per_s2: i64) -> bool {
            self.now = self.now.wrapping_add(10);
            self.speed -= mm_per_s2 * 2_704 / 1_000;
            if self.braking.motor_rpm.is_some() {
                self.braking.motor_rpm = Some(i16::try_from(self.speed / 1_000).unwrap());
            }
            self.lamps.step(
                Instant::from_millis(self.now),
                &self.braking,
                &self.parameters,
                &Drivetrain::default(),
            )
        }

        /// The lamps after `steps`.
        fn run(&mut self, steps: usize, mm_per_s2: i64) -> bool {
            (0..steps).fold(false, |_, _| self.step(mm_per_s2))
        }
    }

    #[test]
    fn a_brake_turns_them_on_and_off_at_once() {
        let mut bench = Bench::new();
        assert!(!bench.step(0));
        bench.braking.brake_applied = true;
        assert!(bench.step(0));
        bench.braking.motor_rpm = None;
        assert!(bench.step(0));
        bench.braking.brake_applied = false;
        assert!(!bench.step(0));
    }

    #[test]
    fn they_come_on_at_0_8_and_go_off_below_0_7() {
        for (deceleration, on) in [(-1_000, false), (600, false), (770, false), (830, true)] {
            assert_eq!(Bench::new().run(100, deceleration), on, "{deceleration}");
        }

        let mut bench = Bench::new();
        assert!(bench.run(100, 1_000));
        assert!(bench.run(100, 730));
        assert!(!bench.run(100, 670));
        assert!(!bench.run(100, 730));
    }

    /// The car rolls at a constant speed first.
    #[test]
    fn they_follow_within_the_measuring_time() {
        let mut bench = Bench::new();
        bench.run(100, 0);
        // 0.8 of 1.6 m/s² are there after half of the time.
        let steps = (1..100).find(|_| bench.step(1_600)).unwrap();
        assert!((14..=20).contains(&steps), "{steps}");

        bench.run(100, 1_600);
        let steps = (1..100).find(|_| !bench.step(0)).unwrap();
        assert!((14..=22).contains(&steps), "{steps}");
    }

    /// Uphill the car slows down by itself.
    #[test]
    fn they_need_a_regeneration_of_more_than_5_nm() {
        let nm = MillinewtonMetres::from_newton_metres;
        for (direction, torque, on) in [
            (Direction::Drive, nm(-6), true),
            (Direction::Drive, nm(-5), false),
            (Direction::Drive, nm(0), false),
            (Direction::Drive, nm(50), false),
            (Direction::Reverse, nm(6), true),
            (Direction::Reverse, nm(5), false),
            (Direction::Reverse, nm(-50), false),
            (Direction::Neutral, nm(0), false),
        ] {
            let mut bench = Bench::new();
            bench.run(100, 1_500);
            bench.braking.direction = direction;
            bench.braking.torque = torque;
            assert_eq!(bench.step(1_500), on, "{direction:?} {torque:?}");
        }
    }

    /// The motor turns the other way in reverse.
    #[test]
    fn a_car_that_slows_down_in_reverse_has_them_on() {
        let mut bench = Bench::new();
        bench.braking.direction = Direction::Reverse;
        bench.braking.torque = -REGENERATION;
        bench.speed = -3_000_000;
        assert!(bench.run(50, -1_500));
        assert!(!bench.run(50, 1_500));
    }

    #[test]
    fn a_lost_motor_speed_starts_the_measurement_again() {
        let mut bench = Bench::new();
        assert!(bench.run(100, 1_500));
        let speed = bench.braking.motor_rpm.take();
        assert!(!bench.step(1_500));
        bench.braking.motor_rpm = speed;
        assert!(!bench.run(29, 1_500));
        assert!(bench.run(2, 1_500));
    }

    #[test]
    fn a_parameter_outside_its_bounds_is_refused() {
        let good = StopLampParameters::default();
        assert_eq!(good.check(), Ok(()));
        for bad in [
            StopLampParameters {
                deceleration: Acceleration::from_millimetres_per_second_squared(1_201),
                ..good
            },
            StopLampParameters {
                measuring_time: Duration::from_millis(99),
                ..good
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }
}
