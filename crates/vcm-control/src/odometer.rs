//! The distance the car has driven. The `main-firmware` wiki page has the rules
//! under "Odometer".

use ecu_core::{Distance, Instant, Speed};

/// Adds up the distance from the speed of the car, in either direction.
#[derive(Debug, Clone)]
pub struct Odometer {
    /// `None` when the stored reading could not be read. It then stays
    /// unknown, because counting from zero would replace the real one.
    reading: Option<Distance>,
    /// Driven since the last whole metre, in 0.1 km/h times milliseconds.
    rest: u32,
    last_step: Instant,
}

impl Odometer {
    /// One metre in the unit of `rest`.
    const METRE: u32 = 36_000;

    pub const fn new(now: Instant, reading: Option<Distance>) -> Self {
        Self {
            reading,
            rest: 0,
            last_step: now,
        }
    }

    /// Goes on from `reading`, which the service tool has written.
    pub fn set(&mut self, reading: Distance) {
        self.reading = Some(reading);
        self.rest = 0;
    }

    /// Adds the distance since the last step at `speed`, and returns the
    /// reading. Nothing is added while the speed is not known.
    pub fn step(&mut self, now: Instant, speed: Option<Speed>) -> Option<Distance> {
        let time = now - self.last_step;
        self.last_step = now;
        if let Some(speed) = speed {
            let driven =
                u64::from(self.rest) + u64::from(speed.as_deci_kmh()) * u64::from(time.as_millis());
            let metre = u64::from(Self::METRE);
            // The remainder is below one metre, so it fits.
            self.rest = u32::try_from(driven % metre).unwrap_or(0);
            let metres = u32::try_from(driven / metre).unwrap_or(u32::MAX);
            self.reading = self
                .reading
                .map(|reading| reading + Distance::from_metres(metres));
        }
        self.reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const fn metres(metres: u32) -> Option<Distance> {
        Some(Distance::from_metres(metres))
    }

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn deci_kmh(speed: u16) -> Option<Speed> {
        Some(Speed::from_deci_kmh(speed))
    }

    /// Steps of 10 ms from `start` for `seconds`, at one speed.
    fn drive(odometer: &mut Odometer, start: u32, seconds: u32, speed: Option<Speed>) -> u32 {
        for step in 1..=seconds * 100 {
            odometer.step(ms(start.wrapping_add(step * 10)), speed);
        }
        start.wrapping_add(seconds * 1_000)
    }

    #[test]
    fn it_adds_up_the_speed_over_time() {
        for (speed, seconds, expected) in [
            (360, 10, 100),
            (1_000, 3_600, 100_000),
            (1, 3_600, 100),
            (0, 3_600, 0),
        ] {
            let mut odometer = Odometer::new(ms(0), metres(5_000));
            let now = drive(&mut odometer, 0, seconds, deci_kmh(speed));

            assert_eq!(odometer.step(ms(now), None), metres(5_000 + expected));
        }
    }

    /// 0.1 km/h moves the car 0.28 mm in a step.
    #[test]
    fn what_is_left_of_a_metre_is_kept_between_steps() {
        let mut odometer = Odometer::new(ms(0), metres(0));
        let now = drive(&mut odometer, 0, 35, deci_kmh(1));
        assert_eq!(odometer.step(ms(now), None), metres(0));
        // Also while the speed is not known.
        let now = drive(&mut odometer, now, 100, None);
        drive(&mut odometer, now, 1, deci_kmh(1));
        assert_eq!(odometer.reading, metres(1));
    }

    #[test]
    fn nothing_is_added_while_the_speed_is_not_known() {
        let mut odometer = Odometer::new(ms(0), metres(7));
        let now = drive(&mut odometer, 0, 60, None);
        assert_eq!(odometer.reading, metres(7));

        // The minute without a speed is not made up for.
        assert_eq!(odometer.step(ms(now + 10), deci_kmh(1_000)), metres(7));
    }

    #[test]
    fn it_counts_while_the_clock_wraps() {
        let start = u32::MAX - 5_000;
        let mut odometer = Odometer::new(ms(start), metres(0));
        drive(&mut odometer, start, 10, deci_kmh(360));

        assert_eq!(odometer.reading, metres(100));
    }

    #[test]
    fn it_goes_on_from_a_reading_that_is_set() {
        for before in [metres(900), None] {
            let mut odometer = Odometer::new(ms(0), before);
            // 99.9 m, so that a remainder is left.
            let now = drive(&mut odometer, 0, 9, deci_kmh(399));
            odometer.set(Distance::from_kilometres(80_000));
            assert_eq!(odometer.step(ms(now), deci_kmh(0)), metres(80_000_000));
            drive(&mut odometer, now, 10, deci_kmh(360));

            assert_eq!(odometer.reading, metres(80_000_100));
        }
    }

    #[test]
    fn an_unknown_reading_stays_unknown() {
        let mut odometer = Odometer::new(ms(0), None);
        drive(&mut odometer, 0, 100, deci_kmh(1_000));

        assert_eq!(odometer.reading, None);
    }

    #[test]
    fn it_stops_at_the_largest_distance() {
        let mut odometer = Odometer::new(ms(0), metres(u32::MAX - 3));
        drive(&mut odometer, 0, 10, deci_kmh(360));

        assert_eq!(odometer.reading, metres(u32::MAX));
    }

    proptest! {
        #[test]
        fn it_never_decreases(
            start: u32,
            steps in proptest::collection::vec(
                (any::<u32>(), proptest::option::of(any::<u16>())),
                1..200,
            ),
        ) {
            let mut odometer = Odometer::new(ms(0), metres(start));
            let mut before = metres(start);
            for (now, speed) in steps {
                let after = odometer.step(ms(now), speed.map(Speed::from_deci_kmh));

                prop_assert!(after >= before);
                before = after;
            }
        }
    }
}
