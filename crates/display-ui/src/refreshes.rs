//! Counts whether the drawing keeps up with the screen.

use core::time::Duration;

/// The refreshes of a screen since it started.
#[derive(Debug, Clone)]
pub struct Refreshes {
    period: Duration,
    longest_draw: Duration,
    missed: u32,
    underruns: u32,
    /// Since the last summary.
    shown: u32,
    elapsed: Duration,
    drawing: Duration,
}

/// What [`Refreshes`] has to tell once a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// New pictures per second in the last second, in hundredths.
    pub centihertz: u32,
    /// The average time to draw a picture in the last second.
    pub average_draw: Duration,
    /// The longest time to draw a picture since the screen started.
    pub longest_draw: Duration,
    /// Refreshes since the start that showed the old picture again.
    pub missed: u32,
    /// Since the start: how often the screen got no pixel in time.
    pub underruns: u32,
}

impl Refreshes {
    const SUMMARY_PERIOD: Duration = Duration::from_secs(1);

    /// None yet, on a screen that refreshes every `period`.
    pub const fn new(period: Duration) -> Self {
        Self {
            period,
            longest_draw: Duration::ZERO,
            missed: 0,
            underruns: 0,
            shown: 0,
            elapsed: Duration::ZERO,
            drawing: Duration::ZERO,
        }
    }

    /// Counts a new picture that was shown `since_last` after the one
    /// before and took `drawing` to draw. Returns a summary when a second
    /// has passed since the last one.
    pub fn record(
        &mut self,
        since_last: Duration,
        drawing: Duration,
        underruns: u32,
    ) -> Option<Summary> {
        self.longest_draw = self.longest_draw.max(drawing);
        self.missed = self.missed.saturating_add(self.missed_in(since_last));
        self.underruns = self.underruns.saturating_add(underruns);
        self.shown += 1;
        self.elapsed += since_last;
        self.drawing += drawing;
        if self.elapsed < Self::SUMMARY_PERIOD {
            return None;
        }

        let summary = Summary {
            centihertz: u32::try_from(
                u128::from(self.shown) * 100_000_000 / self.elapsed.as_micros(),
            )
            .unwrap_or(u32::MAX),
            average_draw: self.drawing / self.shown,
            longest_draw: self.longest_draw,
            missed: self.missed,
            underruns: self.underruns,
        };
        self.shown = 0;
        self.elapsed = Duration::ZERO;
        self.drawing = Duration::ZERO;
        Some(summary)
    }

    /// The whole periods in `since_last`, to the nearest, without the one
    /// that every picture takes.
    fn missed_in(&self, since_last: Duration) -> u32 {
        let periods = (since_last + self.period / 2)
            .as_micros()
            .checked_div(self.period.as_micros())
            .unwrap_or(0);
        u32::try_from(periods).unwrap_or(u32::MAX).saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_micros(16_850);
    const DRAWING: Duration = Duration::from_millis(2);

    /// Records on-time refreshes until there is a summary.
    fn second(refreshes: &mut Refreshes) -> Summary {
        (0..100)
            .find_map(|_| refreshes.record(PERIOD, DRAWING, 0))
            .expect("a summary within 100 refreshes")
    }

    #[test]
    fn a_drawing_that_keeps_up_misses_nothing() {
        let summary = second(&mut Refreshes::new(PERIOD));

        assert_eq!(summary.centihertz, 5934);
        assert_eq!(summary.average_draw, DRAWING);
        assert_eq!(summary.longest_draw, DRAWING);
        assert_eq!((summary.missed, summary.underruns), (0, 0));
    }

    #[test]
    fn a_picture_that_is_early_or_late_within_its_refresh_is_not_missed() {
        let mut refreshes = Refreshes::new(PERIOD);
        for since_last in [0, 100, 9_000, 16_850, 25_000] {
            refreshes.record(Duration::from_micros(since_last), DRAWING, 0);
        }
        assert_eq!(second(&mut refreshes).missed, 0);
    }

    #[test]
    fn each_period_too_many_is_a_missed_refresh() {
        let mut refreshes = Refreshes::new(PERIOD);
        refreshes.record(2 * PERIOD, DRAWING, 0);
        refreshes.record(4 * PERIOD, DRAWING, 0);
        assert_eq!(second(&mut refreshes).missed, 1 + 3);
    }

    #[test]
    fn the_worst_is_kept_for_later_summaries() {
        let mut refreshes = Refreshes::new(PERIOD);
        refreshes.record(2 * PERIOD, 5 * DRAWING, 3);
        second(&mut refreshes);

        let summary = second(&mut refreshes);
        assert_eq!(summary.average_draw, DRAWING);
        assert_eq!(summary.longest_draw, 5 * DRAWING);
        assert_eq!((summary.missed, summary.underruns), (1, 3));
    }

    #[test]
    fn a_screen_without_a_period_does_not_panic() {
        let mut refreshes = Refreshes::new(Duration::ZERO);
        assert_eq!(second(&mut refreshes).missed, 0);
        assert!(refreshes.record(Duration::MAX / 2, DRAWING, 0).is_some());
    }
}
