//! The movement of the speedometer needle.

use aphid_can::VEHICLE_STATUS_PERIOD_MS;
use ecu_core::{Duration, Instant, Speed};

/// The speed the needle points at, in metres per hour. It is finer than the
/// 0.1 km/h of [`Speed`], so the needle does not move in visible steps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct NeedleSpeed(u32);

impl NeedleSpeed {
    pub const fn from_metres_per_hour(metres_per_hour: u32) -> Self {
        Self(metres_per_hour)
    }

    pub const fn as_metres_per_hour(self) -> u32 {
        self.0
    }

    /// The speed `elapsed` of the way through `period` from this speed to
    /// `target`, and `target` from then on.
    fn toward(self, target: Self, elapsed: Duration, period: Duration) -> Self {
        if elapsed >= period {
            return target;
        }
        let (elapsed, period) = (
            u64::from(elapsed.as_millis()),
            u64::from(period.as_millis()),
        );
        let way = u64::from(self.0.abs_diff(target.0)) * elapsed / period;
        // Not more than the difference between two u32, so it fits.
        let way = u32::try_from(way).unwrap_or(u32::MAX);
        if target > self {
            Self(self.0.saturating_add(way))
        } else {
            Self(self.0.saturating_sub(way))
        }
    }
}

impl From<Speed> for NeedleSpeed {
    fn from(speed: Speed) -> Self {
        Self(u32::from(speed.as_deci_kmh()) * 100)
    }
}

/// A needle that moves evenly to each new speed in the time between two
/// messages. It is one message late, and never passes the received speed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Needle {
    from: NeedleSpeed,
    target: NeedleSpeed,
    since: Instant,
}

impl Needle {
    const TRAVEL: Duration = Duration::from_millis(VEHICLE_STATUS_PERIOD_MS);

    /// A needle that stands at `speed`.
    pub(crate) const fn at(now: Instant, speed: NeedleSpeed) -> Self {
        Self {
            from: speed,
            target: speed,
            since: now,
        }
    }

    /// Moves toward `target` and returns where the needle is at `now`.
    pub(crate) fn follow(&mut self, now: Instant, target: NeedleSpeed) -> NeedleSpeed {
        if target != self.target {
            *self = Self {
                from: self.speed(now),
                target,
                since: now,
            };
        }
        let speed = self.speed(now);
        if speed == self.target {
            // Arrived. Without this the wrap of the clock would move it.
            self.from = self.target;
        }
        speed
    }

    fn speed(&self, now: Instant) -> NeedleSpeed {
        self.from
            .toward(self.target, now - self.since, Self::TRAVEL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn speed(metres_per_hour: u32) -> NeedleSpeed {
        NeedleSpeed::from_metres_per_hour(metres_per_hour)
    }

    #[test]
    fn it_moves_evenly_and_arrives_with_the_next_message() {
        let mut needle = Needle::at(ms(0), speed(1_000));
        let way: Vec<_> = (0..=6)
            .map(|step| needle.follow(ms(step * 10), speed(2_000)))
            .collect();

        assert_eq!(
            way,
            [1_000, 1_200, 1_400, 1_600, 1_800, 2_000, 2_000].map(speed)
        );
    }

    #[test]
    fn a_new_target_on_the_way_starts_from_where_it_is() {
        let mut needle = Needle::at(ms(0), speed(0));
        needle.follow(ms(0), speed(1_000));

        assert_eq!(needle.follow(ms(20), speed(0)), speed(400));
        assert_eq!(needle.follow(ms(45), speed(0)), speed(200));
        assert_eq!(needle.follow(ms(70), speed(0)), speed(0));
    }

    #[test]
    fn it_stays_when_the_clock_wraps_past_its_start() {
        let mut needle = Needle::at(ms(0), speed(0));
        needle.follow(ms(0), speed(1_000));
        needle.follow(ms(50), speed(1_000));

        assert_eq!(needle.follow(ms(10), speed(1_000)), speed(1_000));
    }

    proptest! {
        /// Whatever the speeds and the times, a step ends between where the
        /// needle was and the received speed.
        #[test]
        fn it_never_passes_the_received_speed(
            start: u16,
            steps in proptest::collection::vec((0u32..200, any::<u16>()), 1..50),
        ) {
            let from_message = |raw| NeedleSpeed::from(Speed::from_deci_kmh(raw));
            let mut now = ms(u32::MAX - 100);
            let mut before = from_message(start);
            let mut needle = Needle::at(now, before);
            for (wait, target) in steps {
                let target = from_message(target);
                now = now + Duration::from_millis(wait);
                // The needle may still finish its way to the target before.
                let resting = needle.speed(now);
                let after = needle.follow(now, target);

                prop_assert!(after >= before.min(resting).min(target));
                prop_assert!(after <= before.max(resting).max(target));
                before = after;
            }
        }
    }
}
