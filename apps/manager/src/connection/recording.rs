//! The recording of the bus. It belongs to the connection, so it goes on whatever
//! page is shown.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use gpui::Context;
use manager_core::recording::Recording;
use manager_core::session::Heard;

use super::{Connection, Live, Phase, Problem};

/// A recording that goes on or has ended. It is there until the next one.
pub enum BusRecording {
    Running(Recording),
    Ended {
        path: PathBuf,
        frames: u64,
        /// Why the file is missing or not complete.
        problem: Option<Problem>,
    },
}

impl BusRecording {
    fn start(path: PathBuf) -> Self {
        match Recording::start(&path) {
            Ok(recording) => Self::Running(recording),
            Err(error) => {
                let advice = match error.kind() {
                    ErrorKind::AlreadyExists => format!(
                        "{} exists already, and a recording never replaces a file. Choose another \
                         name.",
                        path.display()
                    ),
                    _ => format!("{}: {error}.", path.display()),
                };
                Self::Ended {
                    problem: Some(Problem::new("The recording did not start", advice)),
                    path,
                    frames: 0,
                }
            }
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running(_))
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Running(recording) => recording.path(),
            Self::Ended { path, .. } => path,
        }
    }

    /// Without the directory.
    pub fn file_name(&self) -> String {
        let path = self.path();
        path.file_name()
            .unwrap_or(path.as_os_str())
            .display()
            .to_string()
    }

    /// Frames recorded.
    pub fn frames(&self) -> u64 {
        match self {
            Self::Running(recording) => recording.frames(),
            Self::Ended { frames, .. } => *frames,
        }
    }

    pub fn problem(&self) -> Option<&Problem> {
        match self {
            Self::Running(_) => None,
            Self::Ended { problem, .. } => problem.as_ref(),
        }
    }

    fn not_complete(path: &Path, error: &std::io::Error) -> Problem {
        Problem::new(
            "The recording is not complete",
            format!("{}: {error}.", path.display()),
        )
    }
}

impl Live {
    pub fn recording(&self) -> Option<&BusRecording> {
        self.recording.as_ref()
    }

    /// Writes an event, if there is a recording. It ends after an error.
    pub(super) fn record(&mut self, heard: Heard) {
        let Some(BusRecording::Running(recording)) = &mut self.recording else {
            return;
        };
        if let Err(error) = recording.hear(heard) {
            self.recording = Some(BusRecording::Ended {
                path: recording.path().into(),
                frames: recording.frames(),
                problem: Some(BusRecording::not_complete(recording.path(), &error)),
            });
        }
    }

    /// Ends the recording that goes on, and gives it back.
    pub(super) fn end_recording(&mut self) -> Option<&BusRecording> {
        match self.recording.take() {
            Some(BusRecording::Running(recording)) => {
                let path = recording.path().to_path_buf();
                let frames = recording.frames();
                let problem = recording
                    .finish()
                    .err()
                    .map(|error| BusRecording::not_complete(&path, &error));
                Some(self.recording.insert(BusRecording::Ended {
                    path,
                    frames,
                    problem,
                }))
            }
            ended => {
                self.recording = ended;
                None
            }
        }
    }
}

impl Problem {
    /// Tells also about the recording that ended with the connection.
    pub(super) fn with_recording(mut self, recording: &BusRecording) -> Self {
        let text = match recording.problem() {
            Some(problem) => format!("{} {}. {}", self.advice, problem.title, problem.advice),
            None => format!(
                "{} What was recorded until then is in {}.",
                self.advice,
                recording.path().display()
            ),
        };
        self.advice = text.into();
        self
    }
}

impl Connection {
    /// Records to a new file from now on, unless a recording goes on already.
    /// [`Live::recording`] tells how it goes, also when it cannot start.
    pub fn start_recording(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase
            && !live.recording().is_some_and(BusRecording::is_running)
        {
            live.recording = Some(BusRecording::start(path));
            cx.notify();
        }
    }

    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if let Phase::Connected(live) = &mut self.phase {
            live.end_recording();
            cx.notify();
        }
    }
}
