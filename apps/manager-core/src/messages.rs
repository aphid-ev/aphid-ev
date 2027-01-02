//! The list of what is on the bus: one row for each identifier.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use aphid_can::AliveCounter;
use can_usb_protocol::{Frame, FrameId};

use crate::monitor::BusMonitor;
use crate::topic::{Content, Problem, Topic};

/// Every identifier that has been on the bus, in ascending order.
#[derive(Debug, Default)]
pub struct Messages(BTreeMap<FrameId, Row>);

impl Messages {
    pub(crate) fn hear(&mut self, now: Instant, frame: Frame) {
        self.0
            .entry(frame.id())
            .or_insert_with(|| Row::new(now, frame))
            .hear(now, frame);
    }

    /// Frames are missing. The next one of a message can have the counter of the
    /// last one that arrived, and is still a new one.
    pub(crate) fn lose(&mut self) {
        self.0.values_mut().for_each(|row| row.counter = None);
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Row> {
        self.0.values()
    }

    pub fn get(&self, id: FrameId) -> Option<&Row> {
        self.0.get(&id)
    }
}

/// The frames with one identifier.
#[derive(Debug)]
pub struct Row {
    topic: Topic,
    /// The last frame, and when it came.
    frame: Frame,
    time: Instant,
    content: Option<Content>,
    problem: Option<Problem>,
    /// Of the last frame with a right checksum.
    counter: Option<AliveCounter>,
    frames: u64,
    problems: BTreeMap<Problem, u64>,
    /// When the frames of the last [`BusMonitor::MEMORY`] came.
    recent: VecDeque<Instant>,
}

impl Row {
    fn new(now: Instant, frame: Frame) -> Self {
        Self {
            topic: frame.id().into(),
            frame,
            time: now,
            content: None,
            problem: None,
            counter: None,
            frames: 0,
            problems: BTreeMap::new(),
            recent: VecDeque::new(),
        }
    }

    fn hear(&mut self, now: Instant, frame: Frame) {
        self.frame = frame;
        self.time = now;
        self.frames += 1;
        while self
            .recent
            .front()
            .is_some_and(|time| !BusMonitor::remembers(now, *time))
        {
            self.recent.pop_front();
        }
        self.recent.push_back(now);

        (self.content, self.problem) = match self.topic.decode(frame.id(), frame.data()) {
            Ok(content) => (Some(content), self.count(&content)),
            Err(problem) => (None, Some(problem)),
        };
        if let Some(problem) = self.problem {
            *self.problems.entry(problem).or_default() += 1;
        }
    }

    /// Compares the alive counter of a message with the one before it.
    fn count(&mut self, content: &Content) -> Option<Problem> {
        let Content::Message(_, counter) = content else {
            return None;
        };
        let before = self.counter.replace(*counter);
        (before == Some(*counter)).then_some(Problem::RepeatedCounter)
    }

    pub fn id(&self) -> FrameId {
        self.frame.id()
    }

    /// In hexadecimal, with three digits for a standard identifier and eight for
    /// an extended one.
    pub fn id_text(&self) -> String {
        match self.id() {
            FrameId::Standard(id) => format!("{id:03X}"),
            FrameId::Extended(id) => format!("{id:08X}"),
        }
    }

    pub fn topic(&self) -> Topic {
        self.topic
    }

    /// Whether each word of `search` is in the name, the sender or the
    /// identifier. An empty search finds every row.
    pub fn matches(&self, search: &str) -> bool {
        let text = format!(
            "{} {} {}",
            self.topic.name(),
            self.topic.sender(),
            self.id_text()
        )
        .to_lowercase();
        let search = search.to_lowercase();
        search.split_whitespace().all(|word| {
            let digits = word.strip_prefix("0x").unwrap_or(word);
            text.contains(digits)
        })
    }

    /// The bytes of the last frame.
    pub fn data(&self) -> &[u8] {
        self.frame.data()
    }

    /// The bytes in hexadecimal, such as `0C 23`.
    pub fn data_text(&self) -> String {
        let bytes: Vec<_> = self
            .data()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        bytes.join(" ")
    }

    /// What the last frame says. `None` when it has a wrong checksum or is not
    /// understood.
    pub fn content(&self) -> Option<&Content> {
        self.content.as_ref()
    }

    /// What is wrong with the last frame.
    pub fn problem(&self) -> Option<Problem> {
        self.problem
    }

    /// How many frames had this problem.
    pub fn problems(&self, problem: Problem) -> u64 {
        self.problems.get(&problem).copied().unwrap_or(0)
    }

    /// What is or was wrong, in words, such as `1 frame not understood`.
    pub fn warnings(&self) -> impl Iterator<Item = String> {
        self.problems
            .iter()
            .map(|(problem, frames)| problem.counted(*frames))
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The time since the last frame.
    pub fn age(&self, now: Instant) -> Duration {
        now.duration_since(self.time)
    }

    /// Whether an ECU has stopped sending this message: none came for
    /// [`BusMonitor::MEMORY`].
    pub fn has_stopped(&self, now: Instant) -> bool {
        self.topic.period().is_some() && !BusMonitor::remembers(now, self.time)
    }

    /// Frames per second, as a mean over [`BusMonitor::MEMORY`]. `None` for what
    /// is only sent on request, and with fewer than two frames in that time.
    pub fn rate(&self, now: Instant) -> Option<f32> {
        if self.topic.is_on_request() {
            return None;
        }
        let mut recent = self
            .recent
            .iter()
            .filter(|time| BusMonitor::remembers(now, **time));
        let first = recent.next()?;
        let intervals = recent.count();
        let time = self.time.duration_since(*first).as_secs_f32();

        (time > 0.0).then_some(intervals as f32 / time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::{Bms, BmsStatus, Message, TripStatus};

    const TRIP: Message = Message::TripStatus(TripStatus {
        power: ecu_core::Power::from_decawatts(-330),
        odometer: None,
    });

    struct Test {
        messages: Messages,
        now: Instant,
    }

    impl Test {
        fn new() -> Self {
            Self {
                messages: Messages::default(),
                now: Instant::now(),
            }
        }

        fn hear(&mut self, id: u16, data: &[u8]) {
            self.messages.hear(self.now, Frame::new(id, data).unwrap());
        }

        fn message(&mut self, message: &Message, counter: u8) {
            self.hear(message.id(), &message.encode(AliveCounter::new(counter)));
        }

        fn wait(&mut self, millis: u64) {
            self.now += Duration::from_millis(millis);
        }

        fn row(&self, id: u16) -> &Row {
            self.messages.get(FrameId::Standard(id)).unwrap()
        }

        fn rate(&self, id: u16) -> Option<f32> {
            self.row(id).rate(self.now)
        }
    }

    #[test]
    fn a_search_finds_the_name_the_sender_and_the_identifier() {
        let mut test = Test::new();
        test.message(&TRIP, 0);
        let row = test.row(TRIP.id());

        for search in ["", "trip", "STATUS trip", "vcm", "610", "0x610", "vcm 61 "] {
            assert!(row.matches(search), "{search}");
        }
        for search in ["bms", "trip bms", "611", "0x62"] {
            assert!(!row.matches(search), "{search}");
        }
    }

    #[test]
    fn identifiers_and_bytes_are_hexadecimal() {
        let mut test = Test::new();
        test.hear(0x05, &[0x0c, 0x23]);
        let extended = Frame::new(0x1234_u32, &[]).unwrap();
        test.messages.hear(test.now, extended);

        let row = test.row(0x05);
        assert_eq!(
            (row.id_text(), row.data_text()),
            ("005".into(), "0C 23".into())
        );
        let row = test.messages.get(extended.id()).unwrap();
        assert_eq!(
            (row.id_text(), row.data_text()),
            ("00001234".into(), String::new())
        );
    }

    #[test]
    fn a_row_has_the_last_data_the_number_the_rate_and_the_age() {
        let mut test = Test::new();
        for counter in 0..40 {
            test.message(&TRIP, counter);
            test.wait(200);
        }

        let row = test.row(TRIP.id());
        assert_eq!(row.data(), TRIP.encode(AliveCounter::new(39)));
        assert_eq!(
            row.content(),
            Some(&Content::Message(TRIP, AliveCounter::new(7)))
        );
        assert_eq!(row.frames(), 40);
        assert_eq!(row.age(test.now), Duration::from_millis(200));
        assert_eq!(row.problem(), None);
        let rate = test.rate(TRIP.id()).unwrap();
        assert!((4.99..5.01).contains(&rate), "{rate}");
    }

    #[test]
    fn the_rows_are_in_the_order_of_their_identifiers() {
        let mut test = Test::new();
        test.messages
            .hear(test.now, Frame::new(5_u32, &[]).unwrap());
        for id in [0x711, 0x123] {
            test.hear(id, &[0]);
        }
        test.message(&TRIP, 0);
        test.message(&Message::BmsStatus(Bms::Rear, BmsStatus::default()), 0);

        let ids: Vec<_> = test.messages.rows().map(Row::id).collect();
        assert_eq!(
            ids,
            [
                FrameId::Extended(5),
                FrameId::Standard(0x112),
                FrameId::Standard(0x123),
                FrameId::Standard(0x610),
                FrameId::Standard(0x711),
            ]
        );
    }

    #[test]
    fn a_wrong_checksum_is_marked_until_the_next_good_frame_and_counted() {
        let mut test = Test::new();
        test.message(&TRIP, 0);
        let mut data = TRIP.encode(AliveCounter::new(1));
        data[0] ^= 1;
        test.hear(TRIP.id(), &data);

        let row = test.row(TRIP.id());
        assert_eq!(row.problem(), Some(Problem::WrongChecksum));
        assert_eq!(row.content(), None);
        assert_eq!(row.data(), data);

        test.message(&TRIP, 2);
        let row = test.row(TRIP.id());
        assert_eq!(row.problem(), None);
        assert_eq!(row.problems(Problem::WrongChecksum), 1);
        assert_eq!(row.problems(Problem::RepeatedCounter), 0);
        assert_eq!(row.frames(), 3);
    }

    #[test]
    fn a_repeated_counter_is_marked_and_still_shows_the_content() {
        let mut test = Test::new();
        for counter in [3, 3, 3, 4] {
            test.message(&TRIP, counter);
            let row = test.row(TRIP.id());
            assert!(row.content().is_some());
        }
        assert_eq!(test.row(TRIP.id()).problem(), None);
        assert_eq!(test.row(TRIP.id()).problems(Problem::RepeatedCounter), 2);

        // The two controllers have a counter each.
        for bms in [Bms::Front, Bms::Rear] {
            let message = Message::BmsStatus(bms, BmsStatus::default());
            test.message(&message, 4);
            assert_eq!(test.row(message.id()).problem(), None);
        }
    }

    #[test]
    fn the_same_counter_after_lost_frames_is_no_repeat() {
        let mut test = Test::new();
        test.message(&TRIP, 3);
        test.messages.lose();
        test.message(&TRIP, 3);

        assert_eq!(test.row(TRIP.id()).problem(), None);
    }

    #[test]
    fn a_message_that_stops_is_marked_and_keeps_its_data() {
        let mut test = Test::new();
        for counter in 0..10 {
            test.message(&TRIP, counter);
            test.hear(0x123, &[counter]);
            test.wait(200);
        }
        test.wait(1_799);
        assert!(!test.row(TRIP.id()).has_stopped(test.now));

        test.wait(1);
        let row = test.row(TRIP.id());
        assert!(row.has_stopped(test.now));
        assert_eq!(row.age(test.now), Duration::from_secs(2));
        assert_eq!(row.rate(test.now), None);
        assert!(row.content().is_some());
        // Nobody knows whether this one should go on.
        assert!(!test.row(0x123).has_stopped(test.now));
    }

    #[test]
    fn what_is_sent_on_request_has_no_rate_and_does_not_stop() {
        let mut test = Test::new();
        let answer = parameters::Answer::Saved.to_frame(boot_protocol::NodeId::VCM);
        for _ in 0..5 {
            test.hear(answer.id, &answer.data);
            test.hear(0x123, &[]);
            test.wait(100);
        }

        assert_eq!(test.rate(answer.id), None);
        let unknown = test.rate(0x123).unwrap();
        assert!((9.99..10.01).contains(&unknown), "{unknown}");
        test.wait(5_000);
        assert!(!test.row(answer.id).has_stopped(test.now));
    }
}
