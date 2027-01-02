//! Sessions that replay a recorded log in place of the CAN/USB interface, to
//! look at a drive afterwards. [`can_usb_host::LogReader`] has the format.

use std::fs::File;
use std::future::Future;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use can_usb_host::{LogReader, LoggedFrame, ReadLogError, TimedEvent};
use can_usb_protocol::{BusEvent, Frame};
use tokio::time::{Instant, Sleep, sleep_until};

use crate::session::{ConnectError, End, Heard, Interface, Session, Source};

/// How fast a log is replayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// With the time between the frames that the recording has.
    Recorded,
    /// As fast as the slowest listener takes them.
    Fastest,
}

impl Session {
    /// A session that gives the frames of a log to its listeners and then ends.
    /// It starts when it has a listener. Nothing can be sent in it.
    ///
    /// The events have the time of the recording. What a log has besides frames,
    /// such as bus errors, is left out.
    pub async fn replay(path: impl Into<PathBuf>, pace: Pace) -> Result<Self, ConnectError> {
        let path = path.into();

        Self::open(async move || match File::open(&path) {
            Ok(file) => Ok((Replay::new(BufReader::new(file), pace), Source::Log(path))),
            Err(error) => Err(ConnectError::Log { path, error }),
        })
        .await
    }
}

/// A log as the [`Interface`] of a session.
struct Replay<R> {
    log: LogReader<R>,
    /// `None` replays as fast as possible.
    clock: Option<Clock>,
    /// The next frame, which waits for its time.
    next: Option<LoggedFrame>,
    skipped: u64,
}

impl<R: BufRead> Replay<R> {
    fn new(log: R, pace: Pace) -> Self {
        Self {
            log: LogReader::new(log),
            clock: match pace {
                Pace::Recorded => Some(Clock::default()),
                Pace::Fastest => None,
            },
            next: None,
            skipped: 0,
        }
    }

    fn read(&mut self) -> Result<LoggedFrame, End> {
        loop {
            match self.log.next() {
                Some(Ok(frame)) => return Ok(frame),
                Some(Err(ReadLogError::Line { .. })) => self.skipped += 1,
                // The line is not text. The reader goes on after it.
                Some(Err(ReadLogError::Io(error))) if error.kind() == ErrorKind::InvalidData => {
                    self.skipped += 1;
                }
                Some(Err(error)) => return Err(End::Failed(error.to_string())),
                None => {
                    return Err(End::LogEnded {
                        skipped: self.skipped,
                    });
                }
            }
        }
    }
}

impl<R: BufRead> Interface for Replay<R> {
    const WAITS_FOR_LISTENERS: bool = true;

    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Result<TimedEvent, End>> {
        let frame = match self.next {
            Some(frame) => frame,
            None => self.read()?,
        };
        if let Some(clock) = &mut self.clock {
            self.next = Some(frame);
            ready!(clock.poll_due(frame.time_us, cx));
            self.next = None;
        }

        Poll::Ready(Ok(TimedEvent {
            time_us: frame.time_us,
            event: BusEvent::Frame {
                // The clock of the interface wraps in the same way.
                timestamp_us: frame.time_us as u32,
                frame: frame.frame,
            },
        }))
    }

    /// There is no claim for a log, so nothing gets here.
    fn poll_send(&mut self, _: &Frame, _: &mut Context<'_>) -> Poll<Result<(), End>> {
        Poll::Ready(Err(End::Failed("a log takes no frames".into())))
    }

    fn poll_flush(&mut self, _: &mut Context<'_>) -> Poll<Result<(), End>> {
        Poll::Ready(Ok(()))
    }
}

/// The time of the recording as an [`Instant`](std::time::Instant), for a
/// [`BusMonitor`](crate::monitor::BusMonitor) and a log that is replayed faster
/// than it was recorded.
#[derive(Debug)]
pub struct RecordedClock {
    now: std::time::Instant,
    /// Of the latest event.
    time_us: Option<u64>,
}

impl Default for RecordedClock {
    fn default() -> Self {
        Self {
            now: std::time::Instant::now(),
            time_us: None,
        }
    }
}

impl RecordedClock {
    /// When `heard` was recorded. The time stands still when the recording goes
    /// back, because the interface that recorded it had started over.
    pub fn at(&mut self, heard: Heard) -> std::time::Instant {
        if let Heard::Event(TimedEvent { time_us, .. }) = heard {
            let before = self.time_us.replace(time_us).unwrap_or(time_us);
            self.now += Duration::from_micros(time_us.saturating_sub(before));
        }
        self.now
    }

    /// The time of the latest event.
    pub fn now(&self) -> std::time::Instant {
        self.now
    }
}

/// Tells when a frame of the recording is due.
#[derive(Default)]
struct Clock(Option<Due>);

/// The latest frame.
struct Due {
    time_us: u64,
    at: Instant,
    timer: Pin<Box<Sleep>>,
}

impl Clock {
    /// Ready when it is time for the frame recorded at `time_us`. The first one
    /// is due at once. So is one with an earlier time than the frame before it,
    /// because the interface that recorded it had started over.
    fn poll_due(&mut self, time_us: u64, cx: &mut Context<'_>) -> Poll<()> {
        let due = self.0.get_or_insert_with(|| {
            let at = Instant::now();
            Due {
                time_us,
                at,
                timer: Box::pin(sleep_until(at)),
            }
        });
        if due.time_us != time_us {
            due.at += Duration::from_micros(time_us.saturating_sub(due.time_us));
            due.time_us = time_us;
            due.timer.as_mut().reset(due.at);
        }

        due.timer.as_mut().poll(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{ClaimError, LISTENER_EVENTS, Listener, State};

    /// The simulated car for 20 ms: 16 frames, a comment and a broken line.
    const LOG: &str = include_str!("../tests/data/parked.log");
    const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/parked.log");

    /// A session on the runtime of the test, so that it shares its clock.
    fn replay(log: impl Into<Vec<u8>>, pace: Pace) -> Session {
        let log = std::io::Cursor::new(log.into());
        let (session, run) = Session::start(Replay::new(log, pace), Source::Log(PATH.into()));
        tokio::spawn(run);
        session
    }

    /// The times of the frames that `listener` hears, in the recording and since
    /// the first one, in microseconds.
    async fn times(mut listener: Listener) -> Vec<(u64, u64)> {
        let mut begin = None;
        let mut times = Vec::new();
        while let Some(heard) = listener.next().await {
            let Heard::Event(event) = heard else {
                panic!("{heard:?}");
            };
            let begin = *begin.get_or_insert_with(Instant::now);
            times.push((event.time_us, begin.elapsed().as_micros() as u64));
        }
        times
    }

    async fn end(session: &Session) -> State {
        let mut state = session.state();
        state.wait_for(State::has_ended).await.unwrap().clone()
    }

    fn log_ended(skipped: u64) -> State {
        State::Ended(End::LogEnded { skipped })
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_pace_of_the_recording() {
        let session = replay(LOG, Pace::Recorded);

        let times = times(session.listen()).await;

        assert_eq!(times.len(), 16);
        assert_eq!(times.last().unwrap().0, 12_021_200);
        for (recorded, heard) in times {
            // The timers of tokio have a resolution of 1 ms.
            let late = heard.checked_sub(recorded - 12_000_000);
            assert!(late.is_some_and(|late| late <= 1000), "{recorded}: {heard}");
        }
        assert_eq!(end(&session).await, log_ended(1));
    }

    #[tokio::test(start_paused = true)]
    async fn goes_on_when_the_clock_of_the_recording_starts_over() {
        let log = "(100.000000) can0 100#\n(0.000000) can0 100#\n(2.000000) can0 100#\n";
        let session = replay(log, Pace::Recorded);

        assert_eq!(
            times(session.listen()).await,
            [(100_000_000, 0), (0, 0), (2_000_000, 2_000_000)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_recorded_clock_has_the_time_of_the_log_at_every_pace() {
        let log = "(100.000000) can0 100#\n(100.300000) can0 100#\n\
                   (0.000000) can0 100#\n(2.000000) can0 100#\n";
        let session = replay(log, Pace::Fastest);
        let mut listener = session.listen();
        let mut clock = RecordedClock::default();
        let begin = clock.now();

        let mut times = Vec::new();
        while let Some(heard) = listener.next().await {
            times.push((clock.at(heard) - begin).as_millis());
        }

        assert_eq!(times, [0, 300, 300, 2_300]);
        assert_eq!((clock.now() - begin).as_millis(), 2_300);
    }

    #[tokio::test(start_paused = true)]
    async fn the_fastest_pace_does_not_wait_for_the_recording() {
        let session = replay(LOG, Pace::Fastest);

        let times = times(session.listen()).await;

        assert_eq!(times.len(), 16);
        assert!(times.iter().all(|(_, heard)| *heard == 0));
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_the_first_listener_and_for_a_slow_one() {
        let count = 3 * LISTENER_EVENTS;
        let log: String = (0..count)
            .map(|n| format!("(0.{n:06}) can0 100#\n"))
            .collect();
        let session = replay(log, Pace::Fastest);

        tokio::time::sleep(Duration::from_secs(1)).await;
        let (slow, quick) = (session.listen(), session.listen());
        let quick = tokio::spawn(times(quick));
        tokio::time::sleep(Duration::from_secs(1)).await;

        assert!(!session.state().borrow().has_ended());
        assert_eq!(times(slow).await.len(), count);
        assert_eq!(quick.await.unwrap().len(), count);
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_that_is_not_text_is_skipped_too() {
        let mut log = b"(0.000000) can0 \xff\xfe\n".to_vec();
        log.extend_from_slice(LOG.as_bytes());
        let session = replay(log, Pace::Fastest);

        assert_eq!(times(session.listen()).await.len(), 16);
        assert_eq!(end(&session).await, log_ended(2));
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_can_be_sent() {
        let session = replay(LOG, Pace::Recorded);

        let refused = session.claim("Updating the display").err();

        assert_eq!(refused, Some(ClaimError::Recorded));
    }

    /// On the thread of the session and the real clock.
    #[tokio::test]
    async fn opens_a_file() {
        let session = Session::replay(PATH, Pace::Fastest).await.unwrap();
        assert_eq!(
            *session.state().borrow(),
            State::Connected(Source::Log(PATH.into()))
        );

        assert_eq!(times(session.listen()).await.len(), 16);
        assert_eq!(end(&session).await, log_ended(1));
        // A listener that comes too late is not left waiting.
        assert_eq!(session.listen().next().await, None);
    }

    #[tokio::test]
    async fn a_missing_file_is_named() {
        let error = Session::replay("no/such.log", Pace::Fastest)
            .await
            .err()
            .unwrap();

        assert!(matches!(error, ConnectError::Log { .. }));
        assert!(error.to_string().contains("no/such.log"), "{error}");
    }
}
