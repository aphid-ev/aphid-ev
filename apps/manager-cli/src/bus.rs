//! `manager-cli bus`

use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use can_usb_protocol::FrameId;
use clap::Args;
use manager_core::messages::Row;
use manager_core::monitor::{BusMonitor, BusStatus};
use manager_core::recording::Recording;
use manager_core::replay::{Pace, RecordedClock};
use manager_core::session::{End, Session, State};
use manager_core::topic::{self, Content, Problem};
use serde::Serialize;

use crate::connection::Connection;
use crate::output::Failure;

/// Listen to the bus and show every message that is on it.
///
/// Each identifier has the values of its last frame, the number of frames, the
/// rate and the time since the last frame. Nothing is sent, so an ECU that
/// sleeps is not woken.
#[derive(Args)]
pub struct Bus {
    /// How long to listen. With --replay, how much of the log to read. The
    /// default is then the whole log.
    #[arg(long, value_name = "SECONDS", value_parser = parse_seconds)]
    seconds: Option<Duration>,
    /// Read a recorded log, as fast as possible, and do not connect to the car.
    /// It is from this command, from `can-usb log` or from `candump -L`.
    #[arg(long, value_name = "LOG")]
    replay: Option<PathBuf>,
    /// Write everything that is heard to a new file too, which --replay can read.
    #[arg(long, value_name = "FILE", conflicts_with = "replay")]
    record: Option<PathBuf>,
}

fn parse_seconds(text: &str) -> Result<Duration, &'static str> {
    text.parse()
        .ok()
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .filter(|time| !time.is_zero())
        .ok_or("not a number of seconds above zero")
}

impl Bus {
    /// The slowest messages come every 200 ms, and the temperatures of a pack take
    /// 600 ms.
    const DEFAULT_TIME: Duration = Duration::from_secs(3);

    pub async fn run(&self, connection: &Connection) -> Result<Heard, Failure> {
        match &self.replay {
            Some(_) if connection.is_simulated() => Err(Failure::wrong_arguments(
                "--replay reads a log in place of a car, so it does not go with --simulate",
            )),
            Some(log) => self.read(log.clone()).await,
            None => self.listen(connection).await,
        }
    }

    async fn listen(&self, connection: &Connection) -> Result<Heard, Failure> {
        let session = connection.open().await?;
        // After the connection, so that a failed one leaves no empty file.
        let mut recording = self.start_recording()?;
        let mut listener = session.listen();
        let mut monitor = BusMonitor::default();
        let begin = Instant::now();
        let end = tokio::time::sleep(self.seconds.unwrap_or(Self::DEFAULT_TIME));
        tokio::pin!(end);

        loop {
            let heard = tokio::select! {
                // A busy bus must not keep this from ending.
                biased;
                () = &mut end => break,
                heard = listener.next() => heard,
            };
            let Some(heard) = heard else {
                return Err(Failure::failed(End::of(session.state()).await));
            };
            monitor.hear(Instant::now(), heard);
            if let Some(recording) = &mut recording {
                recording.hear(heard).map_err(Self::not_recorded)?;
            }
        }
        let now = Instant::now();
        session.disconnect().await;

        let mut heard = Heard::new(&monitor, now, now - begin);
        if let Some(recording) = recording {
            heard.recording = Some(recording.path().display().to_string());
            recording.finish().map_err(Self::not_recorded)?;
        }
        Ok(heard)
    }

    fn start_recording(&self) -> Result<Option<Recording>, Failure> {
        let Some(path) = &self.record else {
            return Ok(None);
        };
        Recording::start(path).map(Some).map_err(|error| {
            Failure::failed(format!("could not create {}: {error}", path.display()))
        })
    }

    fn not_recorded(error: std::io::Error) -> Failure {
        Failure::failed(format!("could not write the recording: {error}"))
    }

    /// The times are those of the recording.
    async fn read(&self, log: PathBuf) -> Result<Heard, Failure> {
        let name = log.display().to_string();
        let session = Session::replay(log, Pace::Fastest).await?;
        let mut listener = session.listen();
        let mut monitor = BusMonitor::default();
        let mut clock = RecordedClock::default();
        let begin = clock.now();

        while let Some(heard) = listener.next().await {
            let now = clock.at(heard);
            if self.seconds.is_some_and(|seconds| now - begin > seconds) {
                break;
            }
            monitor.hear(now, heard);
        }
        let skipped = match &*session.state().borrow() {
            State::Ended(End::LogEnded { skipped }) => *skipped,
            State::Ended(end) => return Err(Failure::failed(end)),
            State::Connected(_) => 0,
        };

        let mut heard = Heard::new(&monitor, clock.now(), clock.now() - begin);
        heard.log = Some(name);
        heard.skipped_lines = skipped;
        Ok(heard)
    }
}

/// The result of the command.
#[derive(Serialize)]
pub struct Heard {
    /// The log that was read, `null` for a car.
    log: Option<String>,
    /// Lines of the log that could not be read.
    skipped_lines: u64,
    /// The file that was written.
    recording: Option<String>,
    seconds: f32,
    status: Status,
    load_percent: f32,
    frames: u64,
    bus_errors: u64,
    lost: u64,
    messages: Vec<Message>,
}

/// The names of [`BusStatus`] for a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Silent,
    Active,
    Errors,
    ErrorPassive,
    BusOff,
}

impl From<BusStatus> for Status {
    fn from(status: BusStatus) -> Self {
        match status {
            BusStatus::Silent => Self::Silent,
            BusStatus::Active => Self::Active,
            BusStatus::Errors => Self::Errors,
            BusStatus::ErrorPassive => Self::ErrorPassive,
            BusStatus::BusOff => Self::BusOff,
        }
    }
}

/// One identifier.
#[derive(Serialize)]
struct Message {
    /// In hexadecimal, with three digits for a standard identifier and eight for
    /// an extended one.
    id: String,
    name: &'static str,
    sender: String,
    frames: u64,
    /// `null` for what is only sent on request.
    frames_per_second: Option<f32>,
    /// Since the last frame.
    age_ms: u128,
    /// A message that an ECU sends all the time and that is missing now.
    stopped: bool,
    wrong_checksums: u64,
    repeated_counters: u64,
    not_understood: u64,
    /// What is wrong with the last frame.
    problem: Option<Wrong>,
    /// The bytes of the last frame, in hexadecimal.
    data: String,
    /// What they mean. Empty when that is not known.
    fields: Vec<Field>,
}

/// The names of [`Problem`] for a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Wrong {
    Checksum,
    RepeatedCounter,
    NotUnderstood,
}

impl From<Problem> for Wrong {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::WrongChecksum => Self::Checksum,
            Problem::RepeatedCounter => Self::RepeatedCounter,
            Problem::NotUnderstood => Self::NotUnderstood,
        }
    }
}

#[derive(Serialize)]
struct Field {
    name: &'static str,
    /// What the value means. Empty for a frame of the parameter or the bootloader
    /// protocol.
    description: &'static str,
    /// `null` when the sender does not know it.
    value: Option<String>,
    unit: &'static str,
    #[serde(skip)]
    text: String,
}

impl From<topic::Field> for Field {
    fn from(field: topic::Field) -> Self {
        Self {
            text: field.to_string(),
            name: field.name,
            description: field.description,
            value: field.value,
            unit: field.unit,
        }
    }
}

impl Heard {
    fn new(monitor: &BusMonitor, now: Instant, time: Duration) -> Self {
        Self {
            log: None,
            skipped_lines: 0,
            recording: None,
            seconds: time.as_secs_f32(),
            status: monitor.status(now).into(),
            load_percent: monitor.load_percent(now),
            frames: monitor.frames(),
            bus_errors: monitor.errors(),
            lost: monitor.lost(),
            messages: monitor
                .messages()
                .rows()
                .map(|row| Message::new(row, now))
                .collect(),
        }
    }
}

impl Message {
    fn new(row: &Row, now: Instant) -> Self {
        let data: Vec<_> = row
            .data()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();

        Self {
            id: match row.id() {
                FrameId::Standard(id) => format!("{id:03X}"),
                FrameId::Extended(id) => format!("{id:08X}"),
            },
            name: row.topic().name(),
            sender: row.topic().sender().to_string(),
            frames: row.frames(),
            frames_per_second: row.rate(now),
            age_ms: row.age(now).as_millis(),
            stopped: row.has_stopped(now),
            wrong_checksums: row.problems(Problem::WrongChecksum),
            repeated_counters: row.problems(Problem::RepeatedCounter),
            not_understood: row.problems(Problem::NotUnderstood),
            problem: row.problem().map(Into::into),
            data: data.join(" "),
            fields: row
                .content()
                .map(Content::fields)
                .into_iter()
                .flatten()
                .map(Into::into)
                .collect(),
        }
    }

    /// What is or was wrong, in words.
    fn warnings(&self) -> Vec<String> {
        let counted = [
            (self.wrong_checksums, "with a wrong checksum"),
            (self.repeated_counters, "with a repeated counter"),
            (self.not_understood, "not understood"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| {
            let frames = if count == 1 { "frame" } else { "frames" };
            format!("{count} {frames} {what}")
        });

        self.stopped
            .then(|| "stopped".to_string())
            .into_iter()
            .chain(counted)
            .collect()
    }
}

impl fmt::Display for Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} frames in {:.1} s, load {:.0} %, {} bus errors, {} lost.",
            self.frames, self.seconds, self.load_percent, self.bus_errors, self.lost
        )?;
        match self.status {
            Status::Silent | Status::Active | Status::Errors => {}
            Status::ErrorPassive => f.write_str(" The interface is error passive.")?,
            Status::BusOff => f.write_str(" The interface has left the bus (bus-off).")?,
        }
        if self.skipped_lines > 0 {
            write!(
                f,
                " Lines of the log that could not be read: {}.",
                self.skipped_lines
            )?;
        }
        if let Some(recording) = &self.recording {
            write!(f, " Recorded to {recording}.")?;
        }

        if self.messages.is_empty() {
            return f.write_str("\nNothing was heard.");
        }
        self.messages
            .iter()
            .try_for_each(|message| write!(f, "\n{message}"))
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rate = match self.frames_per_second {
            Some(rate) => format!("{rate:.0}/s"),
            None => "-".into(),
        };
        write!(
            f,
            "  {:<8} {:<21} {:<14} {:>6} {:>6} frames {:>6} ms ago  {}",
            self.id, self.name, self.sender, rate, self.frames, self.age_ms, self.data
        )?;
        let warnings = self.warnings();
        if !warnings.is_empty() {
            write!(f, "\n    Warning: {}", warnings.join(", "))?;
        }
        if !self.fields.is_empty() {
            let fields: Vec<_> = self.fields.iter().map(|field| &*field.text).collect();
            write!(f, "\n    {}", fields.join(", "))?;
        }
        Ok(())
    }
}
