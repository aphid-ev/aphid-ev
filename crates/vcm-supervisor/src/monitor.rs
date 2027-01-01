//! Checks the monitor MCU runs on the main MCU's behaviour. Each check takes
//! the time of the control cycle, so tests drive time by passing `now`.

use aphid_can::Direction;
use ecu_core::{Debounce, Duration, Instant, MillinewtonMetres};
use ev_can::TorqueRequest;
use vcm_common::torque::{
    CEILING, CREEP_ALLOWANCE, DIRECTION_CHANGE_RPM, LIMIT_DELAY, STANDSTILL_RPM,
};

/// How long the monitor waits for a torque request whose counter has
/// advanced, from the `monitor-firmware` wiki page.
pub const TORQUE_REQUEST_TIMEOUT: Duration = Duration::from_millis(100);

/// What decides how much torque the main application may request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DriveConditions {
    pub pedal_released: bool,
    /// Either brake switch is closed, also while they disagree.
    pub brake_applied: bool,
    /// The speed of the motor, positive forward. `None` when the inverter
    /// has not reported a valid one lately.
    pub motor_rpm: Option<i16>,
}

impl DriveConditions {
    /// The size of `torque` if it accelerates the car, and zero if it brakes
    /// it, as the `safety` wiki page defines them. While the car stands, or
    /// may be standing because the speed is not known, torque in either
    /// direction accelerates.
    pub fn accelerating(&self, torque: MillinewtonMetres) -> u32 {
        let brakes = self.motor_rpm.is_some_and(|rpm| {
            rpm.unsigned_abs() >= STANDSTILL_RPM && (rpm > 0) != (torque.get() > 0)
        });
        if brakes { 0 } else { torque.unsigned_abs() }
    }
}

/// The three limits on the requested torque, each true while it is exceeded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Exceeded {
    released: bool,
    braking: bool,
    ceiling: bool,
}

impl Exceeded {
    fn new(torque: MillinewtonMetres, conditions: &DriveConditions) -> Self {
        let creeps = conditions.accelerating(torque) <= CREEP_ALLOWANCE.unsigned_abs();
        Self {
            released: conditions.pedal_released && !creeps,
            braking: conditions.brake_applied && !creeps,
            ceiling: torque.unsigned_abs() > CEILING.unsigned_abs(),
        }
    }
}

/// Watches the main MCU's torque requests on EV-CAN.
///
/// A request counts only when its counter differs from the one before it,
/// so a main MCU that resends one frame is found. A jump by more than one
/// still counts, because the monitor misses a frame when two arrive in one
/// step. The first request after reset has nothing to compare with and
/// does not count.
///
/// The limits are checked on every request, whether it counts or not: the
/// inverter may follow either.
#[derive(Debug, Clone)]
pub struct TorqueMonitor {
    /// The counter of the last request received, counted or not.
    counter: Option<u8>,
    /// When a request last counted. `None` until one has.
    counted_at: Option<Instant>,
    /// The torque of the last request received, zero before the first one.
    torque: MillinewtonMetres,
    released: Debounce,
    braking: Debounce,
    ceiling: Debounce,
}

impl TorqueMonitor {
    /// A monitor that has seen no request yet.
    pub const fn new() -> Self {
        let limit = Debounce::new(false, LIMIT_DELAY, Duration::ZERO);
        Self {
            counter: None,
            counted_at: None,
            torque: MillinewtonMetres::ZERO,
            released: limit,
            braking: limit,
            ceiling: limit,
        }
    }

    /// Feed the newest torque request since the last step, with the time
    /// of the step.
    pub fn receive(&mut self, now: Instant, request: TorqueRequest) {
        if self
            .counter
            .is_some_and(|counter| counter != request.counter)
        {
            self.counted_at = Some(now);
        }
        self.counter = Some(request.counter);
        self.torque = request.torque;
    }

    /// Checks the last request against the limits, once in every step. True
    /// when one of them has been exceeded for [`LIMIT_DELAY`].
    pub fn update(&mut self, now: Instant, conditions: &DriveConditions) -> bool {
        let exceeded = Exceeded::new(self.torque, conditions);
        // Each limit has its own time, so all of them are updated.
        let released = self.released.update(now, exceeded.released);
        let braking = self.braking.update(now, exceeded.braking);
        let ceiling = self.ceiling.update(now, exceeded.ceiling);
        released || braking || ceiling
    }

    /// Whether the last request is within the limits now, without the delay.
    pub fn is_within_limits(&self, conditions: &DriveConditions) -> bool {
        Exceeded::new(self.torque, conditions) == Exceeded::default()
    }

    /// Whether the last request is close to zero, in either direction.
    pub fn is_unloaded(&self) -> bool {
        self.torque.unsigned_abs() <= CREEP_ALLOWANCE.unsigned_abs()
    }

    /// True while a request has counted within [`TORQUE_REQUEST_TIMEOUT`]
    /// before `now`.
    pub fn is_fresh(&self, now: Instant) -> bool {
        self.counted_at
            .is_some_and(|counted_at| now - counted_at < TORQUE_REQUEST_TIMEOUT)
    }
}

impl Default for TorqueMonitor {
    fn default() -> Self {
        Self::new()
    }
}

/// Watches the direction the main application has selected.
#[derive(Debug, Clone, Default)]
pub struct DirectionMonitor {
    /// The last direction that was not N, and N until there has been one. A
    /// change by way of N is found against it.
    last: Direction,
}

impl DirectionMonitor {
    /// A monitor that has seen neither D nor R yet.
    pub const fn new() -> Self {
        Self {
            last: Direction::Neutral,
        }
    }

    /// Feed the selected direction in every step. True in the step where it
    /// changes between D and R while the motor turns faster than
    /// [`DIRECTION_CHANGE_RPM`].
    ///
    /// A car whose speed is not known may be moving, so the change is a fault
    /// then too. The main application accepts neither D nor R without a speed.
    pub fn update(&mut self, direction: Direction, motor_rpm: Option<i16>) -> bool {
        if direction == Direction::Neutral {
            return false;
        }
        let last = core::mem::replace(&mut self.last, direction);
        let changed = last != Direction::Neutral && last != direction;
        changed && motor_rpm.is_none_or(|rpm| rpm.unsigned_abs() > DIRECTION_CHANGE_RPM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn request(counter: u8) -> TorqueRequest {
        TorqueRequest {
            torque: MillinewtonMetres::ZERO,
            counter,
        }
    }

    const fn mnm(torque: i32) -> MillinewtonMetres {
        MillinewtonMetres::new(torque)
    }

    /// How long it takes until `torque` is a fault under `conditions`, or
    /// `None` when it is not one after a second.
    fn trips_after(torque: i32, conditions: DriveConditions) -> Option<u32> {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(
            ms(0),
            TorqueRequest {
                torque: mnm(torque),
                counter: 0,
            },
        );
        (0..=1_000)
            .step_by(10)
            .find(|now| monitor.update(ms(*now), &conditions))
    }

    const PRESSED: DriveConditions = DriveConditions {
        pedal_released: false,
        brake_applied: false,
        motor_rpm: Some(3_000),
    };
    const RELEASED: DriveConditions = DriveConditions {
        pedal_released: true,
        ..PRESSED
    };
    const BRAKING: DriveConditions = DriveConditions {
        brake_applied: true,
        ..PRESSED
    };

    #[test]
    fn it_starts_without_a_fresh_request() {
        let monitor = TorqueMonitor::new();
        assert!(!monitor.is_fresh(ms(0)));
    }

    #[test]
    fn the_first_request_does_not_count() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(0));
        assert!(!monitor.is_fresh(ms(0)));

        monitor.receive(ms(10), request(1));
        assert!(monitor.is_fresh(ms(10)));
    }

    /// Several rounds of the counter, through the wrap from 3 to 0.
    #[test]
    fn an_advancing_counter_keeps_the_requests_fresh() {
        let mut monitor = TorqueMonitor::new();
        for step in 0..20u8 {
            let now = ms(u32::from(step) * 10);
            monitor.receive(now, request(step % 4));
            if step > 0 {
                assert!(monitor.is_fresh(now), "step {step}");
            }
        }
    }

    /// The monitor reads the newest frame of a step, so a frame can be
    /// skipped.
    #[test]
    fn a_skipped_counter_value_counts() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(3));
        monitor.receive(ms(10), request(1));
        assert!(monitor.is_fresh(ms(10)));
    }

    #[test]
    fn a_repeated_counter_times_out() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(2));
        monitor.receive(ms(10), request(3));
        for now in (20..=100).step_by(10) {
            monitor.receive(ms(now), request(3));
            assert!(monitor.is_fresh(ms(now)), "{now} ms");
        }

        monitor.receive(ms(110), request(3));
        assert!(!monitor.is_fresh(ms(110)));
    }

    #[test]
    fn missing_requests_time_out() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(0));
        monitor.receive(ms(10), request(1));

        assert!(monitor.is_fresh(ms(100)));
        assert!(!monitor.is_fresh(ms(110)));
    }

    #[test]
    fn torque_accelerates_in_the_direction_of_the_speed() {
        let accelerating = |rpm, torque| {
            DriveConditions {
                motor_rpm: rpm,
                ..PRESSED
            }
            .accelerating(mnm(torque))
        };

        assert_eq!(accelerating(Some(3_000), 50_000), 50_000);
        assert_eq!(accelerating(Some(3_000), -50_000), 0);
        assert_eq!(accelerating(Some(-1_000), -50_000), 50_000);
        assert_eq!(accelerating(Some(-1_000), 50_000), 0);
        assert_eq!(accelerating(Some(i16::MIN), 50_000), 0);
        assert_eq!(accelerating(Some(i16::MIN), i32::MIN), 1 << 31);
    }

    /// Below 200 rpm the car counts as standing, and so it does without a
    /// speed.
    #[test]
    fn torque_either_way_accelerates_at_a_standstill() {
        for rpm in [Some(0), Some(199), Some(-199), None] {
            let conditions = DriveConditions {
                motor_rpm: rpm,
                ..PRESSED
            };
            assert_eq!(conditions.accelerating(mnm(50_000)), 50_000, "{rpm:?}");
            assert_eq!(conditions.accelerating(mnm(-50_000)), 50_000, "{rpm:?}");
        }
        for (rpm, torque) in [(200, -50_000), (-200, 50_000)] {
            let conditions = DriveConditions {
                motor_rpm: Some(rpm),
                ..PRESSED
            };
            assert_eq!(conditions.accelerating(mnm(torque)), 0, "{rpm} rpm");
        }
    }

    #[test]
    fn accelerating_torque_with_the_pedal_released_or_the_brake_applied() {
        for conditions in [RELEASED, BRAKING] {
            assert_eq!(trips_after(10_000, conditions), None);
            assert_eq!(trips_after(10_250, conditions), Some(200));
            // Regeneration, as much as the ceiling allows.
            assert_eq!(trips_after(-210_000, conditions), None);

            let reversing = DriveConditions {
                motor_rpm: Some(-1_000),
                ..conditions
            };
            assert_eq!(trips_after(-10_000, reversing), None);
            assert_eq!(trips_after(-10_250, reversing), Some(200));
            assert_eq!(trips_after(210_000, reversing), None);

            for rpm in [Some(0), None] {
                let standing = DriveConditions {
                    motor_rpm: rpm,
                    ..conditions
                };
                for sign in [1, -1] {
                    assert_eq!(trips_after(sign * 10_000, standing), None);
                    assert_eq!(trips_after(sign * 10_250, standing), Some(200));
                }
            }
        }
    }

    #[test]
    fn the_ceiling_holds_in_both_directions_at_any_speed() {
        for rpm in [Some(3_000), Some(-3_000), Some(0), None] {
            let conditions = DriveConditions {
                motor_rpm: rpm,
                ..PRESSED
            };
            for sign in [1, -1] {
                assert_eq!(trips_after(sign * 210_000, conditions), None);
                assert_eq!(trips_after(sign * 210_250, conditions), Some(200));
            }
        }
    }

    #[test]
    fn a_limit_exceeded_for_less_than_200_ms_is_no_fault() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(
            ms(0),
            TorqueRequest {
                torque: mnm(50_000),
                counter: 0,
            },
        );
        for round in 0..5 {
            let start = round * 1_000;
            for now in (start..start + 200).step_by(10) {
                assert!(!monitor.update(ms(now), &RELEASED), "{now} ms");
            }
            assert!(!monitor.update(ms(start + 200), &PRESSED));
        }
    }

    #[test]
    fn a_request_that_does_not_count_is_checked_too() {
        let mut monitor = TorqueMonitor::new();
        for _ in 0..2 {
            monitor.receive(
                ms(0),
                TorqueRequest {
                    torque: mnm(50_000),
                    counter: 3,
                },
            );
        }

        assert!(!monitor.is_fresh(ms(0)));
        assert!(!monitor.is_within_limits(&RELEASED));
        assert!(monitor.is_within_limits(&PRESSED));
    }

    const D: Direction = Direction::Drive;
    const N: Direction = Direction::Neutral;
    const R: Direction = Direction::Reverse;

    /// Whether the last of `directions` is a fault at `rpm`. None of those
    /// before it is one, at a standstill.
    fn direction_trips(directions: &[Direction], rpm: Option<i16>) -> bool {
        let mut monitor = DirectionMonitor::new();
        let (last, before) = directions.split_last().unwrap();
        for direction in before {
            assert!(!monitor.update(*direction, Some(0)));
        }
        monitor.update(*last, rpm)
    }

    #[test]
    fn a_change_between_d_and_r_trips_above_500_rpm() {
        for change in [&[D, R][..], &[R, D], &[D, N, R], &[R, N, N, D]] {
            for (rpm, trips) in [
                (Some(0), false),
                (Some(500), false),
                (Some(-500), false),
                (Some(501), true),
                (Some(-501), true),
                (Some(i16::MIN), true),
                (None, true),
            ] {
                assert_eq!(direction_trips(change, rpm), trips, "{change:?} {rpm:?}");
            }
        }
    }

    /// The first direction after reset, neutral at any speed, and the same
    /// direction again after neutral.
    #[test]
    fn any_other_step_of_the_direction_is_no_fault() {
        for step in [&[D][..], &[R], &[N, D], &[D, N], &[R, N], &[D, N, D]] {
            for rpm in [Some(6_000), Some(-6_000), None] {
                assert!(!direction_trips(step, rpm), "{step:?} {rpm:?}");
            }
        }
    }

    /// Only the change counts, so a car that was reversed at a standstill may
    /// roll on, whichever way.
    #[test]
    fn rolling_against_the_direction_is_no_fault() {
        for direction in [D, R] {
            let mut monitor = DirectionMonitor::new();
            for rpm in [0, 600, 3_000, -600, -3_000] {
                assert!(!monitor.update(direction, Some(rpm)), "{direction:?} {rpm}");
            }
        }
    }
}
