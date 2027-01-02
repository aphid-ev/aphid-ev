//! Records what a [`Listener`](crate::session::Listener) hears to a file, in the
//! format of [`can_usb_host::LogWriter`].
//! [`Session::replay`](crate::session::Session::replay) plays it back.

use std::fs::File;
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use can_usb_host::{LogWriter, TimedEvent};
use can_usb_protocol::BusEvent;

use crate::session::Heard;

/// A recording that goes on. The caller gives it what it hears, so it has
/// exactly the frames that a [`BusMonitor`](crate::monitor::BusMonitor) beside it
/// counts. Dropping it also ends it, without telling whether the end of the file
/// could be written.
pub struct Recording {
    path: PathBuf,
    log: LogWriter<BufWriter<File>>,
    /// Of the last event, on the clock of the interface.
    time_us: u64,
}

impl Recording {
    /// Starts a new file. An existing one is never replaced.
    pub fn start(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let file = File::create_new(&path)?;

        Ok(Self {
            path,
            log: LogWriter::new(BufWriter::new(file)),
            time_us: 0,
        })
    }

    /// Writes an event. What the listener missed is a line with the number of
    /// lost events, as when the interface loses them. After an error the
    /// recording is not complete, and the caller ends it.
    pub fn hear(&mut self, heard: Heard) -> io::Result<()> {
        let event = match heard {
            Heard::Event(event) => event,
            Heard::Missed(lost) => TimedEvent {
                time_us: self.time_us,
                event: BusEvent::Overrun {
                    timestamp_us: 0,
                    lost: lost.try_into().unwrap_or(u16::MAX),
                },
            },
        };
        self.time_us = event.time_us;
        self.log.write(&event)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Frames recorded.
    pub fn frames(&self) -> u64 {
        self.log.frames
    }

    /// Ends the recording. The file is complete when this succeeds.
    pub fn finish(mut self) -> io::Result<()> {
        self.log.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::BusMonitor;
    use crate::replay::{Pace, RecordedClock};
    use crate::session::Session;
    use crate::simulation::Simulation;
    use can_usb_protocol::{BusError, Frame};
    use std::time::Instant;

    /// A file that does not exist. Each test has its own.
    fn new_file(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join("aphid-manager-tests");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("{name}-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn frame(time_us: u64, id: u16) -> Heard {
        Heard::Event(TimedEvent {
            time_us,
            event: BusEvent::Frame {
                timestamp_us: 0,
                frame: Frame::new(id, &[1, 2]).unwrap(),
            },
        })
    }

    #[test]
    fn writes_frames_and_what_is_missing() {
        let path = new_file("written");
        let mut recording = Recording::start(&path).unwrap();
        recording.hear(frame(1_000_000, 0x100)).unwrap();
        recording.hear(Heard::Missed(3)).unwrap();
        recording
            .hear(Heard::Event(TimedEvent {
                time_us: 1_500_000,
                event: BusEvent::BusError {
                    timestamp_us: 0,
                    error: BusError::Acknowledge,
                },
            }))
            .unwrap();
        recording.hear(frame(2_000_000, 0x101)).unwrap();
        assert_eq!((recording.frames(), recording.path()), (2, path.as_path()));
        recording.finish().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 4, "{text}");
        assert_eq!(lines[0], "(0000000001.000000) can0 100#0102");
        assert_eq!(lines[1], "# (0000000001.000000) Overrun(3 lost)");
        assert!(
            lines[2].starts_with("# (0000000001.500000) Error("),
            "{text}"
        );
        assert_eq!(lines[3], "(0000000002.000000) can0 101#0102");
    }

    #[test]
    fn never_replaces_a_file() {
        let path = new_file("existing");
        std::fs::write(&path, "a drive").unwrap();

        let error = Recording::start(&path).err().unwrap();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a drive");
        std::fs::remove_file(path).unwrap();
    }

    /// Starts and stops while the list goes on, and reads the file back into
    /// another list.
    #[tokio::test]
    async fn a_recording_of_the_simulated_car_is_read_back() {
        let path = new_file("read-back");
        let session = Session::simulate(&Simulation::default()).await.unwrap();
        let mut listener = session.listen();
        let mut monitor = BusMonitor::default();
        let mut recorded = BusMonitor::default();
        let mut recording = None;
        for count in 0..90 {
            let heard = listener.next().await.unwrap();
            let now = Instant::now();
            monitor.hear(now, heard);
            match count {
                30 => recording = Some(Recording::start(&path).unwrap()),
                60 => recording.take().unwrap().finish().unwrap(),
                _ => {}
            }
            if let Some(recording) = &mut recording {
                recording.hear(heard).unwrap();
                recorded.hear(now, heard);
            }
        }
        session.disconnect().await;
        assert_eq!((monitor.frames(), recorded.frames()), (90, 30));

        let session = Session::replay(&path, Pace::Fastest).await.unwrap();
        let mut listener = session.listen();
        let mut read = BusMonitor::default();
        let mut clock = RecordedClock::default();
        while let Some(heard) = listener.next().await {
            read.hear(clock.at(heard), heard);
        }
        std::fs::remove_file(path).unwrap();

        let rows = |monitor: &BusMonitor| {
            let rows = monitor.messages().rows();
            rows.map(|row| (row.id(), row.data().to_vec(), row.frames()))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&read), rows(&recorded));
    }
}
