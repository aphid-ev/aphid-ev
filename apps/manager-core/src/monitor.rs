//! Watches how the bus is doing: what is on it, how full it is and whether
//! frames go wrong.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, Instant};

use can_usb_host::TimedEvent;
use can_usb_protocol::{Bitrate, BusEvent, BusState, Config};

use crate::messages::Messages;
use crate::session::Heard;

/// How the bus is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusStatus {
    /// Nothing has been received for [`BusMonitor::MEMORY`].
    Silent,
    Active,
    /// There was an error on the bus within [`BusMonitor::MEMORY`].
    Errors,
    /// There are so many errors that the interface only signals them passively.
    ErrorPassive,
    /// The interface has left the bus after too many errors.
    BusOff,
}

impl fmt::Display for BusStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Silent => "Bus silent",
            Self::Active => "Bus active",
            Self::Errors => "Bus errors",
            Self::ErrorPassive => "Many bus errors",
            Self::BusOff => "Bus-off",
        })
    }
}

/// Counts what a [`Listener`](crate::session::Listener) hears. The caller gives
/// the time, which must not go backwards.
#[derive(Debug)]
pub struct BusMonitor {
    state: BusState,
    last_error: Option<Instant>,
    messages: Messages,
    /// When the first frame came.
    begin: Option<Instant>,
    /// When the frames of the last [`Self::MEMORY`] came, and their bits.
    recent: VecDeque<(Instant, u32)>,
    frames: u64,
    errors: u64,
    lost: u64,
}

impl Default for BusMonitor {
    fn default() -> Self {
        Self {
            state: BusState::ErrorActive,
            last_error: None,
            messages: Messages::default(),
            begin: None,
            recent: VecDeque::new(),
            frames: 0,
            errors: 0,
            lost: 0,
        }
    }
}

impl BusMonitor {
    /// How long the last frames and the last error count. The slowest messages
    /// on Aphid-CAN come once a second.
    pub const MEMORY: Duration = Duration::from_secs(2);

    /// The rate that [`Session::connect`](crate::session::Session::connect)
    /// starts the bus with.
    const BITRATE: Bitrate = Config::DEFAULT.bitrate;

    /// The period of the fastest messages. The load is never a mean over less,
    /// because the first frame alone would fill the bus.
    const SHORTEST_MEAN: Duration = Duration::from_millis(10);

    pub fn hear(&mut self, now: Instant, heard: Heard) {
        let event = match heard {
            Heard::Event(TimedEvent { event, .. }) => event,
            Heard::Missed(events) => {
                self.lose(events);
                return;
            }
        };

        match event {
            BusEvent::Frame { frame, .. } => {
                self.forget(now);
                self.recent.push_back((now, frame.bits()));
                self.frames += 1;
                self.begin.get_or_insert(now);
                self.messages.hear(now, frame);
            }
            BusEvent::BusError { .. } => {
                self.last_error = Some(now);
                self.errors += 1;
            }
            BusEvent::BusState { state, .. } => self.state = state,
            BusEvent::Overrun { lost, .. } => self.lose(lost.into()),
        }
    }

    fn lose(&mut self, events: u64) {
        self.lost += events;
        self.messages.lose();
    }

    fn forget(&mut self, now: Instant) {
        while self
            .recent
            .front()
            .is_some_and(|(time, _)| !Self::remembers(now, *time))
        {
            self.recent.pop_front();
        }
    }

    pub(crate) fn remembers(now: Instant, time: Instant) -> bool {
        now.duration_since(time) < Self::MEMORY
    }

    pub fn status(&self, now: Instant) -> BusStatus {
        let remembers = |time| Self::remembers(now, time);

        match self.state {
            BusState::BusOff => BusStatus::BusOff,
            BusState::ErrorPassive => BusStatus::ErrorPassive,
            BusState::ErrorActive if self.last_error.is_some_and(remembers) => BusStatus::Errors,
            BusState::ErrorActive => match self.recent.back() {
                Some((time, _)) if remembers(*time) => BusStatus::Active,
                _ => BusStatus::Silent,
            },
        }
    }

    /// Frames received in a second, as a mean over the same time as
    /// [`Self::load_percent`].
    pub fn rate(&self, now: Instant) -> f32 {
        self.remembered(now).count() as f32 / self.mean_over(now).as_secs_f32()
    }

    fn remembered(&self, now: Instant) -> impl Iterator<Item = &(Instant, u32)> {
        self.recent
            .iter()
            .filter(move |(time, _)| Self::remembers(now, *time))
    }

    fn mean_over(&self, now: Instant) -> Duration {
        self.begin
            .map_or(Self::MEMORY, |begin| now.duration_since(begin))
            .clamp(Self::SHORTEST_MEAN, Self::MEMORY)
    }

    /// Share of the bus that the received frames took, in percent, as a mean
    /// over [`Self::MEMORY`], or since the first frame if that is less. It is without stuff bits, see
    /// [`Frame::bits`](can_usb_protocol::Frame::bits). What the manager sends
    /// itself is not in it.
    pub fn load_percent(&self, now: Instant) -> f32 {
        let bits: u32 = self.remembered(now).map(|(_, bits)| bits).sum();
        let room = Self::BITRATE.bits_per_second() as f32 * self.mean_over(now).as_secs_f32();

        bits as f32 / room * 100.0
    }

    /// What is on the bus, by identifier.
    pub fn messages(&self) -> &Messages {
        &self.messages
    }

    /// Frames received.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Errors on the bus.
    pub fn errors(&self) -> u64 {
        self.errors
    }

    /// Frames and other events that were lost on the way, because the interface
    /// or this program was too slow.
    pub fn lost(&self) -> u64 {
        self.lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topic::Problem;
    use aphid_can::{AliveCounter, Message, VCM_SUPERVISOR_ID};
    use can_usb_protocol::{BusError, Frame};

    struct Test {
        monitor: BusMonitor,
        now: Instant,
    }

    impl Test {
        fn new() -> Self {
            Self {
                monitor: BusMonitor::default(),
                now: Instant::now(),
            }
        }

        fn hear(&mut self, event: BusEvent) {
            let event = TimedEvent { time_us: 0, event };
            self.monitor.hear(self.now, Heard::Event(event));
        }

        fn frame(&mut self) {
            self.hear(BusEvent::Frame {
                timestamp_us: 0,
                frame: Frame::new(0x123u16, &[0; 8]).unwrap(),
            });
        }

        fn error(&mut self) {
            self.hear(BusEvent::BusError {
                timestamp_us: 0,
                error: BusError::Acknowledge,
            });
        }

        fn state(&mut self, state: BusState) {
            self.hear(BusEvent::BusState {
                timestamp_us: 0,
                state,
                tec: 0,
                rec: 0,
            });
        }

        fn status(&self) -> BusStatus {
            self.monitor.status(self.now)
        }
    }

    #[test]
    fn a_bus_with_frames_is_active_until_they_stop() {
        let mut test = Test::new();
        assert_eq!(test.status(), BusStatus::Silent);

        test.frame();
        assert_eq!(test.status(), BusStatus::Active);

        test.now += Duration::from_secs(1);
        assert_eq!(test.status(), BusStatus::Active);
        test.now += Duration::from_secs(1);
        assert_eq!(test.status(), BusStatus::Silent);
    }

    #[test]
    fn an_error_shows_for_a_while_also_between_frames() {
        let mut test = Test::new();
        test.error();
        test.frame();
        assert_eq!(test.status(), BusStatus::Errors);

        test.now += BusMonitor::MEMORY;
        test.frame();
        assert_eq!(test.status(), BusStatus::Active);
        assert_eq!(test.monitor.errors(), 1);
    }

    #[test]
    fn a_state_of_the_controller_shows_until_it_reports_another() {
        let mut test = Test::new();
        test.frame();
        for (state, status) in [
            (BusState::ErrorPassive, BusStatus::ErrorPassive),
            (BusState::BusOff, BusStatus::BusOff),
        ] {
            test.state(state);
            test.now += Duration::from_secs(60);
            assert_eq!(test.status(), status);
        }

        test.state(BusState::ErrorActive);
        test.frame();
        assert_eq!(test.status(), BusStatus::Active);
    }

    #[test]
    fn a_full_bus_has_a_load_of_a_hundred_percent() {
        let mut test = Test::new();
        // A frame of 111 bits takes 222 us at 500 kbit/s.
        for _ in 0..20_000 {
            test.frame();
            test.now += Duration::from_micros(222);
        }

        let load = test.monitor.load_percent(test.now);
        assert!((99.5..100.5).contains(&load), "{load}");
        let rate = test.monitor.rate(test.now);
        assert!((4500.0..4510.0).contains(&rate), "{rate}");
        assert_eq!(test.monitor.frames(), 20_000);

        test.now += BusMonitor::MEMORY;
        assert_eq!(test.monitor.load_percent(test.now), 0.0);
    }

    #[test]
    fn the_load_is_right_soon_after_the_first_frame() {
        let mut test = Test::new();
        // A frame of 111 bits each ms is 22.2 % of the bus.
        for _ in 0..100 {
            test.frame();
            test.now += Duration::from_millis(1);
        }

        let load = test.monitor.load_percent(test.now);
        assert!((22.0..22.5).contains(&load), "{load}");
    }

    #[test]
    fn a_loss_keeps_the_next_frame_from_counting_as_a_repeat() {
        let data = Message::VcmSupervisor(None).encode(AliveCounter::default());
        let mut test = Test::new();
        let frame = BusEvent::Frame {
            timestamp_us: 0,
            frame: Frame::new(VCM_SUPERVISOR_ID, &data).unwrap(),
        };
        let repeats = |test: &Test| {
            let row = test.monitor.messages().rows().next().unwrap();
            row.problems(Problem::RepeatedCounter)
        };

        test.hear(frame);
        test.monitor.hear(test.now, Heard::Missed(1));
        test.hear(frame);
        assert_eq!(repeats(&test), 0);
        test.hear(frame);
        assert_eq!(repeats(&test), 1);
    }

    #[test]
    fn counts_what_the_interface_and_the_program_lost() {
        let mut test = Test::new();
        test.hear(BusEvent::Overrun {
            timestamp_us: 0,
            lost: 7,
        });
        test.monitor.hear(test.now, Heard::Missed(100));

        assert_eq!(test.monitor.lost(), 107);
    }
}
