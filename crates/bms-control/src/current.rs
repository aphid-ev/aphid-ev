//! The zero point of the string current.

use ecu_core::Instant;
use ecu_core::{Debounce, Duration, Milliamperes};

/// How long the contactors have been open before the current counts as
/// zero.
pub const SETTLE: Duration = Duration::from_millis(100);
/// How many milliseconds of current make one measurement of the offset.
pub const OFFSET_SAMPLES: u16 = 200;
/// The largest offset that is taken. The amplifier has at most 0.5 A. More
/// comes from a broken shunt lead, or from a current through a contactor
/// that has welded.
pub const MAX_OFFSET: Milliamperes = Milliamperes::new(1_000);

/// The offset of the current measurement, measured while no current can
/// flow. Zero until the first measurement is complete.
#[derive(Debug, Clone)]
pub struct CurrentOffset {
    offset: Milliamperes,
    settled: Debounce,
    sum: i64,
    samples: u16,
}

impl CurrentOffset {
    pub const fn new() -> Self {
        Self {
            offset: Milliamperes::ZERO,
            settled: Debounce::new(false, SETTLE, Duration::ZERO),
            sum: 0,
            samples: 0,
        }
    }

    pub const fn get(&self) -> Milliamperes {
        self.offset
    }

    /// Takes the `currents` measured since the last call. A measurement
    /// starts over when a contactor closes, and a new one follows each
    /// complete one, so the offset is from just before the close.
    pub fn update(
        &mut self,
        now: Instant,
        contactors_open: bool,
        currents: impl Iterator<Item = Milliamperes>,
    ) {
        if !self.settled.update(now, contactors_open) {
            self.restart();
            return;
        }

        for current in currents {
            self.sum += i64::from(current.get());
            self.samples += 1;
            if self.samples == OFFSET_SAMPLES {
                self.finish();
            }
        }
    }

    fn finish(&mut self) {
        let mean = i32::try_from(self.sum / i64::from(OFFSET_SAMPLES)).map(Milliamperes::new);
        if let Ok(mean) = mean
            && mean.unsigned_abs() <= MAX_OFFSET.unsigned_abs()
        {
            self.offset = mean;
        }
        self.restart();
    }

    fn restart(&mut self) {
        self.sum = 0;
        self.samples = 0;
    }
}

impl Default for CurrentOffset {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `offset` for `steps` steps of 10 ms from `start`, with a
    /// constant current. Returns the time of the next step.
    fn run(
        offset: &mut CurrentOffset,
        start: Instant,
        steps: u32,
        open: bool,
        milliamperes: i32,
    ) -> Instant {
        for step in 0..steps {
            let now = start + Duration::from_millis(step * 10);
            offset.update(now, open, [Milliamperes::new(milliamperes); 10].into_iter());
        }
        start + Duration::from_millis(steps * 10)
    }

    #[test]
    fn it_is_measured_after_the_contactors_have_been_open() {
        let mut offset = CurrentOffset::new();
        // 100 ms to settle and 200 ms to measure.
        let now = run(&mut offset, Instant::ZERO, 29, true, 480);
        assert_eq!(offset.get(), Milliamperes::ZERO);

        run(&mut offset, now, 1, true, 480);
        assert_eq!(offset.get(), Milliamperes::new(480));
    }

    #[test]
    fn it_is_the_mean() {
        let mut offset = CurrentOffset::new();
        let now = run(&mut offset, Instant::ZERO, 10, true, 0);
        let now = run(&mut offset, now, 10, true, -700);
        run(&mut offset, now, 10, true, 100);

        assert_eq!(offset.get(), Milliamperes::new(-300));
    }

    #[test]
    fn a_current_through_closed_contactors_does_not_change_it() {
        let mut offset = CurrentOffset::new();
        let now = run(&mut offset, Instant::ZERO, 30, true, 200);
        run(&mut offset, now, 1_000, false, 900);

        assert_eq!(offset.get(), Milliamperes::new(200));
    }

    #[test]
    fn a_close_discards_an_incomplete_measurement() {
        let mut offset = CurrentOffset::new();
        // 190 of the 200 samples.
        let now = run(&mut offset, Instant::ZERO, 29, true, 800);
        let now = run(&mut offset, now, 1, false, 800);
        run(&mut offset, now, 30, true, 100);

        assert_eq!(offset.get(), Milliamperes::new(100));
    }

    #[test]
    fn the_newest_measurement_counts() {
        let mut offset = CurrentOffset::new();
        let now = run(&mut offset, Instant::ZERO, 30, true, 200);
        run(&mut offset, now, 20, true, 300);

        assert_eq!(offset.get(), Milliamperes::new(300));
    }

    #[test]
    fn one_above_the_limit_is_not_taken() {
        for (current, expected) in [
            (1_000, 1_000),
            (1_001, 200),
            (-1_000, -1_000),
            (-640_000, 200),
        ] {
            let mut offset = CurrentOffset::new();
            let now = run(&mut offset, Instant::ZERO, 30, true, 200);
            run(&mut offset, now, 20, true, current);

            assert_eq!(offset.get(), Milliamperes::new(expected), "{current} mA");
        }
    }
}
