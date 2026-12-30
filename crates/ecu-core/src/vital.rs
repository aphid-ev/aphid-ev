//! Which tasks have to run for the watchdog to be fed.
//!
//! The step loop shows that it runs by feeding the watchdog itself. A binary
//! can have other tasks that must not stop, such as the CAN receiver. Each
//! of them reports through a [`Vital`], and the loop asks [`Vitals`] before
//! it feeds the watchdog.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::filter::Timeout;
use crate::time::{Duration, Instant};

/// A task that must not stop. The binary keeps it in a `static`, which the
/// task and the step loop share.
#[derive(Debug)]
pub struct Vital {
    period: Duration,
    reported: AtomicBool,
}

impl Vital {
    /// A task that reports at least once every `period`.
    pub const fn new(period: Duration) -> Self {
        Self {
            period,
            reported: AtomicBool::new(false),
        }
    }

    /// Called by the task to show that it still runs. A task that waits for
    /// something that may never come, such as a CAN frame, has to stop
    /// waiting in time to report.
    pub fn report(&self) {
        self.reported.store(true, Ordering::Relaxed);
    }

    /// Whether the task has reported since the last call.
    fn take_report(&self) -> bool {
        self.reported.swap(false, Ordering::Relaxed)
    }
}

/// Decides whether the step loop may feed the watchdog: only while every
/// [`Vital`] keeps reporting.
#[derive(Debug)]
pub struct Vitals<'a, const N: usize> {
    tasks: [(&'a Vital, Timeout); N],
}

impl<'a, const N: usize> Vitals<'a, N> {
    /// Every task gets its period from `now` for its first report.
    pub fn new(now: Instant, tasks: [&'a Vital; N]) -> Self {
        Self {
            tasks: tasks.map(|task| (task, Timeout::started(now, task.period))),
        }
    }

    /// True while every task has reported within its period. Without tasks
    /// it is always true, and the watchdog guards the step loop alone.
    pub fn may_feed(&mut self, now: Instant) -> bool {
        let mut all_run = true;
        // Every task is checked in each call, so no report is left for later.
        for (task, timeout) in &mut self.tasks {
            if task.take_report() {
                timeout.restart(now);
            }
            all_run &= !timeout.is_expired(now);
        }
        all_run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn vital(period: u32) -> Vital {
        Vital::new(Duration::from_millis(period))
    }

    #[test]
    fn the_loop_alone_may_always_feed() {
        let mut vitals = Vitals::new(ms(0), []);

        assert!(vitals.may_feed(ms(0)));
        assert!(vitals.may_feed(ms(1_000_000)));
    }

    #[test]
    fn a_task_that_keeps_reporting_lets_the_loop_feed() {
        let task = vital(50);
        let mut vitals = Vitals::new(ms(0), [&task]);

        for now in (10..1000).step_by(10) {
            if now % 40 == 0 {
                task.report();
            }
            assert!(vitals.may_feed(ms(now)), "at {now} ms");
        }
    }

    #[test]
    fn a_task_that_stops_ends_the_feeding_after_its_period() {
        let task = vital(50);
        let mut vitals = Vitals::new(ms(0), [&task]);

        task.report();
        assert!(vitals.may_feed(ms(10)));
        assert!(vitals.may_feed(ms(59)));
        assert!(!vitals.may_feed(ms(60)));
        assert!(!vitals.may_feed(ms(70)));
    }

    #[test]
    fn a_task_that_never_starts_ends_the_feeding() {
        let task = vital(50);
        let mut vitals = Vitals::new(ms(1000), [&task]);

        assert!(vitals.may_feed(ms(1049)));
        assert!(!vitals.may_feed(ms(1050)));
    }

    #[test]
    fn one_stopped_task_is_enough() {
        let (first, second) = (vital(50), vital(50));
        for stopped in [&first, &second] {
            let mut vitals = Vitals::new(ms(0), [&first, &second]);
            for now in (10..50).step_by(10) {
                first.report();
                second.report();
                assert!(vitals.may_feed(ms(now)));
            }
            for now in (50..=90).step_by(10) {
                for task in [&first, &second] {
                    if !core::ptr::eq(task, stopped) {
                        task.report();
                    }
                }
                assert_eq!(vitals.may_feed(ms(now)), now < 90, "at {now} ms");
            }
        }
    }

    #[test]
    fn each_task_has_its_own_period() {
        let (fast, slow) = (vital(20), vital(200));
        let mut vitals = Vitals::new(ms(0), [&fast, &slow]);

        for now in (10..200).step_by(10) {
            fast.report();
            assert!(vitals.may_feed(ms(now)), "at {now} ms");
        }
        fast.report();
        assert!(!vitals.may_feed(ms(200)));
    }

    /// A report counts for one period only, also when another task is what
    /// keeps the watchdog from being fed.
    #[test]
    fn a_report_is_used_once() {
        let (stopped, task) = (vital(10), vital(50));
        let mut vitals = Vitals::new(ms(0), [&stopped, &task]);

        task.report();
        assert!(!vitals.may_feed(ms(20)));
        assert!(!task.take_report());
    }

    #[test]
    fn across_the_wrap_of_the_clock() {
        let task = vital(50);
        let mut vitals = Vitals::new(ms(u32::MAX - 19), [&task]);

        assert!(vitals.may_feed(ms(20)));
        assert!(!vitals.may_feed(ms(30)));
    }
}
