//! The string current: its zero point, its gain, and the correction with both.

use ecu_core::{Debounce, Duration, Fraction, Instant, Milliamperes};

/// How long the contactors have been open before the current counts as
/// zero.
pub const SETTLE: Duration = Duration::from_millis(100);
/// How many milliseconds of current make one measurement of the offset.
pub const OFFSET_SAMPLES: u16 = 200;
/// The largest offset that is taken. The amplifier has at most 0.5 A. More
/// comes from a broken shunt lead, or from a current through a contactor
/// that has welded.
pub const MAX_OFFSET: Milliamperes = Milliamperes::new(1_000);

/// A current as the shunt and its amplifier give it, positive out of the
/// battery. The errors of both are still in it, so only a
/// [`CurrentCorrection`] turns it into a current that other code can use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RawCurrent(Milliamperes);

impl RawCurrent {
    pub const fn new(current: Milliamperes) -> Self {
        Self(current)
    }
}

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
        currents: impl Iterator<Item = RawCurrent>,
    ) {
        if !self.settled.update(now, contactors_open) {
            self.restart();
            return;
        }

        for current in currents {
            self.sum += i64::from(current.0.get());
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

/// Corrects the raw current with the offset, which it measures, and the
/// gain, which is a parameter: `gain * (reading - offset)`.
#[derive(Debug, Clone, Default)]
pub struct CurrentCorrection {
    offset: CurrentOffset,
    /// What rounding to 1 mA left from the last current, in the steps of
    /// [`Fraction`]. The next one gets it, so that rounding does not add up
    /// in the charge.
    remainder: i64,
}

impl CurrentCorrection {
    pub const fn new() -> Self {
        Self {
            offset: CurrentOffset::new(),
            remainder: 0,
        }
    }

    /// Measures the offset, as [`CurrentOffset::update`].
    pub fn measure_offset(
        &mut self,
        now: Instant,
        contactors_open: bool,
        currents: impl Iterator<Item = RawCurrent>,
    ) {
        self.offset.update(now, contactors_open, currents);
    }

    /// The current that flows, from the newest measurement `raw`.
    pub fn correct(&mut self, raw: RawCurrent, gain: Fraction) -> Milliamperes {
        let one = i64::from(Fraction::ONE.as_hundredths_of_percent());
        let current = i64::from((raw.0 - self.offset.get()).get());
        let scaled = current * i64::from(gain.as_hundredths_of_percent()) + self.remainder;

        self.remainder = scaled.rem_euclid(one);
        let whole = scaled.div_euclid(one);
        let saturated = whole.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        Milliamperes::new(saturated as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(hundredths: u16) -> Fraction {
        Fraction::from_hundredths_of_percent(hundredths)
    }

    fn raw(milliamperes: i32) -> RawCurrent {
        RawCurrent::new(Milliamperes::new(milliamperes))
    }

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
            offset.update(now, open, [raw(milliamperes); 10].into_iter());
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

    /// The offset belongs to the reading, so the gain scales what is left.
    #[test]
    fn the_offset_is_subtracted_before_the_gain() {
        let mut correction = CurrentCorrection::new();
        run(&mut correction.offset, Instant::ZERO, 30, true, 1_000);

        assert_eq!(
            correction.correct(raw(101_000), percent(9_500)),
            Milliamperes::new(95_000)
        );
        assert_eq!(
            correction.correct(raw(-99_000), percent(9_500)),
            Milliamperes::new(-95_000)
        );
    }

    #[test]
    fn a_gain_of_one_changes_nothing() {
        let mut correction = CurrentCorrection::new();
        for current in [0, 1, -1, 349_999, -640_000] {
            assert_eq!(
                correction.correct(raw(current), Fraction::ONE),
                Milliamperes::new(current)
            );
        }
    }

    /// 7 mA times 0.95 is 6.65 mA, which no single current can show.
    #[test]
    fn rounding_does_not_add_up() {
        for (gain, current, tenth_of_microamperes) in [
            (9_500, 7, 66_500),
            (9_500, -7, -66_500),
            (10_500, 7, 73_500),
            (10_001, -3, -30_003),
        ] {
            let mut correction = CurrentCorrection::new();
            let sum: i64 = (0..10_000)
                .map(|_| i64::from(correction.correct(raw(current), percent(gain)).get()))
                .sum();

            assert_eq!(sum, tenth_of_microamperes, "{current} mA at {gain}");
        }
    }

    #[test]
    fn each_current_is_within_1_ma() {
        let mut correction = CurrentCorrection::new();
        for current in (-640_000..=640_000).step_by(997) {
            let exact = i64::from(current) * 9_517;
            let corrected = correction.correct(raw(current), percent(9_517));

            assert!((i64::from(corrected.get()) * 10_000 - exact).abs() < 10_000);
        }
    }

    #[test]
    fn the_largest_reading_does_not_overflow() {
        let mut correction = CurrentCorrection::new();
        assert_eq!(
            correction.correct(raw(640_000), percent(11_000)),
            Milliamperes::new(704_000)
        );
        for (current, expected) in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
            assert_eq!(
                correction.correct(raw(current), Fraction::MAX),
                Milliamperes::new(expected)
            );
        }
    }
}
