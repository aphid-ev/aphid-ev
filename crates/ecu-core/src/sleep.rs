//! When a node on Aphid-CAN stops sending and goes to sleep.

use crate::filter::Timeout;
use crate::time::{Duration, Instant};

/// What a node on Aphid-CAN may do, from the time since something kept it awake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SleepStatus {
    /// The node is in use and may send.
    #[default]
    Awake,
    /// The node stays on but sends nothing.
    Quiet,
    /// The node sends nothing and may go to sleep.
    MaySleep,
}

/// The sleep rule that every node with an always-on supply follows, so that
/// they all fall asleep when the car is off.
///
/// Only valid messages from the VCM and requests from the service tool keep
/// a node awake. The application decides which messages those are and calls
/// [`SleepRule::keep_awake`] for them. If it did so for the messages of
/// other nodes too, two nodes could keep each other awake and drain the 12 V
/// battery.
///
/// All nodes stop sending well before the first one sleeps. Traffic wakes a
/// sleeping node, so a late message would otherwise wake one that has just
/// gone to sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SleepRule {
    quiet: Timeout,
    sleep: Timeout,
}

impl SleepRule {
    /// The time without a keep-awake message until the node stops sending.
    pub const QUIET_AFTER: Duration = Duration::from_secs(1);
    /// The time without a keep-awake message until the node may sleep.
    pub const SLEEP_AFTER: Duration = Duration::from_secs(5);

    /// The rule for a node that starts at `now`. The start counts as a
    /// keep-awake message.
    pub const fn new(now: Instant) -> Self {
        Self {
            quiet: Timeout::started(now, Self::QUIET_AFTER),
            sleep: Timeout::started(now, Self::SLEEP_AFTER),
        }
    }

    /// Records a keep-awake message that arrived at `now`.
    pub fn keep_awake(&mut self, now: Instant) {
        self.quiet.restart(now);
        self.sleep.restart(now);
    }

    /// The status at `now`. A node that is `busy` with work that must
    /// end first holds off sleep but still stops sending.
    pub fn status(&self, now: Instant, busy: bool) -> SleepStatus {
        if !self.quiet.is_expired(now) {
            SleepStatus::Awake
        } else if busy || !self.sleep.is_expired(now) {
            SleepStatus::Quiet
        } else {
            SleepStatus::MaySleep
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    #[test]
    fn the_time_runs_from_the_start_of_the_node() {
        let rule = SleepRule::new(ms(300));

        assert_eq!(rule.status(ms(300), false), SleepStatus::Awake);
        assert_eq!(rule.status(ms(1_299), false), SleepStatus::Awake);
        assert_eq!(rule.status(ms(1_300), false), SleepStatus::Quiet);
        assert_eq!(rule.status(ms(5_299), false), SleepStatus::Quiet);
        assert_eq!(rule.status(ms(5_300), false), SleepStatus::MaySleep);
    }

    #[test]
    fn the_time_runs_from_the_last_keep_awake_message() {
        let mut rule = SleepRule::new(ms(0));

        for now in (0..=60_000).step_by(500) {
            rule.keep_awake(ms(now));
            assert_eq!(rule.status(ms(now + 499), false), SleepStatus::Awake);
        }
        assert_eq!(rule.status(ms(60_999), false), SleepStatus::Awake);
        assert_eq!(rule.status(ms(61_000), false), SleepStatus::Quiet);
        assert_eq!(rule.status(ms(65_000), false), SleepStatus::MaySleep);
    }

    #[test]
    fn a_message_before_the_node_sleeps_starts_both_times_again() {
        // While it is quiet, and after sleep was allowed.
        for late in [3_000, 5_010] {
            let mut rule = SleepRule::new(ms(0));

            assert_ne!(rule.status(ms(late), false), SleepStatus::Awake);
            rule.keep_awake(ms(late));
            assert_eq!(rule.status(ms(late + 999), false), SleepStatus::Awake);
            assert_eq!(rule.status(ms(late + 1_000), false), SleepStatus::Quiet);
            assert_eq!(rule.status(ms(late + 4_999), false), SleepStatus::Quiet);
            assert_eq!(rule.status(ms(late + 5_000), false), SleepStatus::MaySleep);
        }
    }

    #[test]
    fn a_busy_node_holds_off_sleep_without_sending() {
        let mut rule = SleepRule::new(ms(0));

        assert_eq!(rule.status(ms(999), true), SleepStatus::Awake);
        for now in (1_000..3_600_000).step_by(1_000) {
            assert_eq!(rule.status(ms(now), true), SleepStatus::Quiet);
        }
        // It may sleep as soon as the work is finished.
        assert_eq!(rule.status(ms(3_600_000), false), SleepStatus::MaySleep);

        rule.keep_awake(ms(3_600_000));
        assert_eq!(rule.status(ms(3_600_000), true), SleepStatus::Awake);
    }

    #[test]
    fn it_works_across_the_wrap_of_the_clock() {
        let mut rule = SleepRule::new(ms(0));
        rule.keep_awake(ms(u32::MAX - 499));

        assert_eq!(rule.status(ms(499), false), SleepStatus::Awake);
        assert_eq!(rule.status(ms(500), false), SleepStatus::Quiet);
        assert_eq!(rule.status(ms(4_500), false), SleepStatus::MaySleep);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Message {
        /// From the VCM. It keeps a node awake.
        Vcm,
        /// The status of a node. It wakes a node but does not keep it awake.
        Status,
    }

    /// A node with an always-on supply that sends its status all the time it
    /// may. It is asleep without a rule, and any traffic wakes it.
    #[derive(Clone, Copy)]
    struct Node {
        rule: Option<SleepRule>,
    }

    impl Node {
        const ASLEEP: Self = Self { rule: None };

        fn receive(&mut self, now: Instant, message: Message) {
            let rule = self.rule.get_or_insert(SleepRule::new(now));
            if message == Message::Vcm {
                rule.keep_awake(now);
            }
        }

        fn step(&mut self, now: Instant) -> Option<Message> {
            match self.rule?.status(now, false) {
                SleepStatus::Awake => Some(Message::Status),
                SleepStatus::Quiet => None,
                SleepStatus::MaySleep => {
                    self.rule = None;
                    None
                }
            }
        }
    }

    /// Two nodes on one bus. Each hears the other on its next step.
    struct Bus {
        nodes: [Node; 2],
        sent: [Option<Message>; 2],
    }

    impl Bus {
        const PERIOD: u32 = 10;

        fn asleep() -> Self {
            Self {
                nodes: [Node::ASLEEP; 2],
                sent: [None; 2],
            }
        }

        /// Runs from `from` to `to`, where each node also receives what
        /// `other` sends it. Returns when the last status was sent.
        fn run(
            &mut self,
            from: u32,
            to: u32,
            other: impl Fn(u32, usize) -> Option<Message>,
        ) -> Option<u32> {
            let mut last = None;
            for now in (from..to).step_by(Self::PERIOD as usize) {
                let heard = [self.sent[1], self.sent[0]];
                for (index, node) in self.nodes.iter_mut().enumerate() {
                    for message in [heard[index], other(now, index)].into_iter().flatten() {
                        node.receive(ms(now), message);
                    }
                    self.sent[index] = node.step(ms(now));
                    if self.sent[index].is_some() {
                        last = Some(now);
                    }
                }
            }
            last
        }

        fn is_asleep(&self) -> bool {
            self.nodes.iter().all(|node| node.rule.is_none())
        }
    }

    #[test]
    fn two_nodes_that_send_fall_asleep_once_the_vcm_stops() {
        let mut bus = Bus::asleep();

        // The second node misses the last half second of the VCM's messages.
        let vcm = |now, node| (now < 10_000 - 500 * node as u32).then_some(Message::Vcm);
        bus.run(0, 10_000, vcm);
        assert!(!bus.is_asleep());

        let last = bus.run(10_000, 15_000, vcm);
        assert!(last.is_some_and(|last| last < 11_000));
        assert!(bus.is_asleep());

        // Nothing wakes them again.
        assert_eq!(bus.run(15_000, 60_000, vcm), None);
        assert!(bus.is_asleep());
    }

    #[test]
    fn a_stray_message_does_not_keep_two_nodes_awake() {
        let mut bus = Bus::asleep();

        // It reaches only the first node, whose status wakes the second.
        let last = bus.run(0, 7_000, |now, node| {
            (now == 0 && node == 0).then_some(Message::Status)
        });

        assert!(last.is_some_and(|last| last > 1_000 - Bus::PERIOD));
        assert!(bus.is_asleep());
    }
}
