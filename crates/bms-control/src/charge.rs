//! The charge out of the battery: the counter in the front BMS, and the
//! receiver that both controllers read it with.

use can2::StringCharge;
use ecu_core::{Duration, Instant, Milliamperes};

/// The largest current that the front BMS can measure, where its amplifier
/// clips.
pub const MAX_CURRENT: Milliamperes = Milliamperes::new(640_000);

/// Adds up the string current of the front BMS.
#[derive(Debug, Clone, Default)]
pub struct ChargeCounter {
    /// In µA·s, which is 1 mA for 1 ms, so that adding rounds nothing. At
    /// [`MAX_CURRENT`] it lasts for 450 years.
    microampere_seconds: i64,
}

impl ChargeCounter {
    pub const fn new() -> Self {
        Self {
            microampere_seconds: 0,
        }
    }

    /// Adds `current` for one millisecond.
    pub fn add_millisecond(&mut self, current: Milliamperes) {
        self.microampere_seconds = self
            .microampere_seconds
            .wrapping_add(i64::from(current.get()));
    }

    /// The sum to send, rounded down. It keeps the low 32 bits, which is the
    /// wrap that [`StringCharge`] has.
    pub const fn reading(&self) -> StringCharge {
        StringCharge::from_milliampere_seconds(self.microampere_seconds.div_euclid(1_000) as i32)
    }
}

/// What a new reading of the counter says about the time since the one
/// before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeUpdate {
    /// This much charge left the battery in `elapsed`, negative for charge
    /// into it.
    Counted {
        milliampere_seconds: i32,
        elapsed: Duration,
    },
    /// The charge in `elapsed` is not known, because the front BMS has
    /// restarted.
    Gap { elapsed: Duration },
}

/// Turns the readings of the counter into the charge between them. A lost
/// reading loses no charge, because the next one has the whole sum.
#[derive(Debug, Clone, Default)]
pub struct ChargeReceiver {
    last: Option<(Instant, StringCharge)>,
}

impl ChargeReceiver {
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Takes a reading that arrived at `now`. `None` for the first one,
    /// which only gives the starting point.
    pub fn receive(&mut self, now: Instant, reading: StringCharge) -> Option<ChargeUpdate> {
        let (then, before) = self.last.replace((now, reading))?;
        let elapsed = now - then;
        let milliampere_seconds = reading.milliampere_seconds_since(before);

        // Both sides in µA·s, as in the counter.
        let charge = u64::from(milliampere_seconds.unsigned_abs()) * 1_000;
        let possible = u64::from(MAX_CURRENT.unsigned_abs()) * u64::from(elapsed.as_millis());

        Some(if charge <= possible {
            ChargeUpdate::Counted {
                milliampere_seconds,
                elapsed,
            }
        } else {
            ChargeUpdate::Gap { elapsed }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn sum(milliampere_seconds: i32) -> StringCharge {
        StringCharge::from_milliampere_seconds(milliampere_seconds)
    }

    const fn counted(milliampere_seconds: i32, millis: u32) -> Option<ChargeUpdate> {
        Some(ChargeUpdate::Counted {
            milliampere_seconds,
            elapsed: Duration::from_millis(millis),
        })
    }

    const fn gap(millis: u32) -> Option<ChargeUpdate> {
        Some(ChargeUpdate::Gap {
            elapsed: Duration::from_millis(millis),
        })
    }

    #[test]
    fn a_current_adds_up_with_its_sign() {
        let mut counter = ChargeCounter::new();
        for _ in 0..1_000 {
            counter.add_millisecond(Milliamperes::new(100_000));
        }
        assert_eq!(counter.reading(), sum(100_000));

        for _ in 0..3_000 {
            counter.add_millisecond(Milliamperes::new(-50_000));
        }
        assert_eq!(counter.reading(), sum(-50_000));
    }

    /// 1 mA is a thousandth of a step of the reading in each millisecond.
    #[test]
    fn a_small_current_does_not_round_away() {
        for (current, expected) in [(1, 3_600), (-1, -3_600)] {
            let mut counter = ChargeCounter::new();
            for _ in 0..3_600_000 {
                counter.add_millisecond(Milliamperes::new(current));
            }

            assert_eq!(counter.reading(), sum(expected));
        }
    }

    #[test]
    fn the_reading_wraps_both_ways() {
        for (start, current, expected) in [
            (i64::from(i32::MAX) * 1_000, 1_000_000, i32::MIN + 999),
            (i64::from(i32::MIN) * 1_000, -1_000_000, i32::MAX - 999),
        ] {
            let mut counter = ChargeCounter {
                microampere_seconds: start,
            };
            let before = counter.reading();
            counter.add_millisecond(Milliamperes::new(current));

            assert_eq!(counter.reading(), sum(expected));
            assert_eq!(
                counter.reading().milliampere_seconds_since(before),
                current / 1_000
            );
        }
    }

    #[test]
    fn the_first_reading_is_only_a_start() {
        let mut receiver = ChargeReceiver::new();

        assert_eq!(receiver.receive(ms(0), sum(1_234_567)), None);
        assert_eq!(
            receiver.receive(ms(100), sum(1_244_567)),
            counted(10_000, 100)
        );
        assert_eq!(
            receiver.receive(ms(200), sum(1_242_567)),
            counted(-2_000, 100)
        );
    }

    #[test]
    fn a_lost_reading_loses_no_charge() {
        let mut receiver = ChargeReceiver::new();
        receiver.receive(ms(0), sum(0));
        receiver.receive(ms(100), sum(25_000));
        // Those at 200 and 300 ms are lost.

        assert_eq!(
            receiver.receive(ms(400), sum(100_000)),
            counted(75_000, 300)
        );
    }

    #[test]
    fn the_wrap_of_the_sum_and_of_the_clock_do_not_matter() {
        let mut receiver = ChargeReceiver::new();
        receiver.receive(ms(u32::MAX - 49), sum(i32::MAX - 4_999));

        assert_eq!(
            receiver.receive(ms(50), sum(i32::MIN + 5_000)),
            counted(10_000, 100)
        );
        assert_eq!(
            receiver.receive(ms(150), sum(i32::MAX - 4_999)),
            counted(-10_000, 100)
        );
    }

    #[test]
    fn a_restart_of_the_front_bms_is_a_gap() {
        let mut receiver = ChargeReceiver::new();
        receiver.receive(ms(0), sum(40_000_000));

        assert_eq!(receiver.receive(ms(600), sum(0)), gap(600));
        // Counts on from the new reading.
        assert_eq!(receiver.receive(ms(700), sum(9_000)), counted(9_000, 100));
    }

    #[test]
    fn the_limit_is_640_a_in_both_directions() {
        for sign in [1, -1] {
            let mut receiver = ChargeReceiver::new();
            receiver.receive(ms(0), sum(0));
            assert_eq!(
                receiver.receive(ms(100), sum(64_000 * sign)),
                counted(64_000 * sign, 100)
            );

            let mut receiver = ChargeReceiver::new();
            receiver.receive(ms(0), sum(0));
            assert_eq!(receiver.receive(ms(100), sum(64_001 * sign)), gap(100));
        }
    }

    #[test]
    fn the_largest_difference_is_a_gap() {
        let mut receiver = ChargeReceiver::new();
        receiver.receive(ms(0), sum(0));

        assert_eq!(receiver.receive(ms(100), sum(i32::MIN)), gap(100));
    }
}
