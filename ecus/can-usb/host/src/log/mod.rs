//! Recordings of the bus in the log format of `candump -L` from can-utils:
//!
//! ```text
//! (0000000012.345678) can0 131#FFED297900000ACA
//! # (0000000012.345901) Overrun(4 lost)
//! ```
//!
//! The time is on the interface's clock, in seconds and microseconds, and
//! not the time of day. A standard identifier has three digits and an
//! extended one eight. An event that is not a frame is a line that starts
//! with `#`. `canplayer` ignores every line that does not start with `(`, and
//! so does [`LogReader`].

use crate::{Error, Result, TimedEvent, Transport, UsbCanDevice};
use can_usb_protocol::{BusEvent, Frame, FrameId};
use std::fmt;
use std::future::Future;
use std::io::{BufRead, Lines, Write};
use std::pin::pin;
use std::str::FromStr;

/// The name of the bus in the log. The format needs one, and the interface
/// has one bus.
const BUS_NAME: &str = "can0";

const MICROS_PER_SECOND: u64 = 1_000_000;

/// A time in the form of the log.
struct LogTime(u64);

impl fmt::Display for LogTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "({:010}.{:06})",
            self.0 / MICROS_PER_SECOND,
            self.0 % MICROS_PER_SECOND
        )
    }
}

impl FromStr for LogTime {
    type Err = LineError;

    fn from_str(text: &str) -> std::result::Result<Self, LineError> {
        text.strip_prefix('(')
            .and_then(|text| text.strip_suffix(')'))
            .and_then(|text| text.split_once('.'))
            .filter(|(seconds, micros)| is_decimal(seconds) && is_decimal(micros))
            .filter(|(_, micros)| micros.len() == 6)
            .and_then(|(seconds, micros)| {
                seconds
                    .parse::<u64>()
                    .ok()?
                    .checked_mul(MICROS_PER_SECOND)?
                    .checked_add(micros.parse().ok()?)
            })
            .map(Self)
            .ok_or(LineError::Time)
    }
}

/// `parse` also takes a sign, which the format does not have.
fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// One frame of a log. Its text is the line without the line break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoggedFrame {
    /// Microseconds on the clock of the interface that recorded it.
    pub time_us: u64,
    pub frame: Frame,
}

impl fmt::Display for LoggedFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {BUS_NAME} ", LogTime(self.time_us))?;
        match self.frame.id() {
            FrameId::Standard(id) => write!(f, "{id:03X}#")?,
            FrameId::Extended(id) => write!(f, "{id:08X}#")?,
        }
        self.frame
            .data()
            .iter()
            .try_for_each(|byte| write!(f, "{byte:02X}"))
    }
}

/// Takes any bus name, and ignores what follows the frame, such as the
/// direction that newer versions of `candump` can add.
impl FromStr for LoggedFrame {
    type Err = LineError;

    fn from_str(line: &str) -> std::result::Result<Self, LineError> {
        let mut words = line.split_ascii_whitespace();
        let time: LogTime = words.next().ok_or(LineError::Time)?.parse()?;
        let (id, data) = words
            .nth(1)
            .and_then(|frame| frame.split_once('#'))
            .ok_or(LineError::Frame)?;

        let data = parse_data(data).ok_or(LineError::Data)?;
        let raw = parse_hex(id).ok_or(LineError::Id)?;
        let frame = match id.len() {
            3 => Frame::new(u16::try_from(raw).map_err(|_| LineError::Id)?, &data),
            8 => Frame::new(raw, &data),
            _ => return Err(LineError::Id),
        };

        Ok(Self {
            time_us: time.0,
            frame: frame.map_err(|_| LineError::Id)?,
        })
    }
}

fn parse_hex(text: &str) -> Option<u32> {
    text.bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| u32::from_str_radix(text, 16).ok())
        .flatten()
}

/// `None` for more than eight bytes, half a byte, and the remote and CAN FD
/// frames that `candump` can write but the interface does not send.
fn parse_data(text: &str) -> Option<Vec<u8>> {
    if text.len() > 2 * Frame::MAX_DATA_LEN {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|digits| {
            let digits = std::str::from_utf8(digits).ok()?;
            let byte = (digits.len() == 2).then(|| parse_hex(digits))??;
            u8::try_from(byte).ok()
        })
        .collect()
}

/// What is wrong with a line of a log.
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    #[error("the time is not (seconds.microseconds)")]
    Time,
    #[error("there is no identifier#data after the time and the bus name")]
    Frame,
    #[error("the identifier is not three or eight hexadecimal digits in range")]
    Id,
    #[error("the data is not up to eight bytes in hexadecimal")]
    Data,
}

#[derive(thiserror::Error, Debug)]
pub enum ReadLogError {
    #[error("Could not read the log: {0}")]
    Io(#[from] std::io::Error),
    #[error("Line {line} of the log: {error}")]
    Line { line: usize, error: LineError },
}

/// The frames of a log, in the order of the file. A line that does not decode
/// gives an error, and the frames after it follow.
pub struct LogReader<R> {
    lines: Lines<R>,
    line: usize,
}

impl<R: BufRead> LogReader<R> {
    pub fn new(input: R) -> Self {
        Self {
            lines: input.lines(),
            line: 0,
        }
    }
}

impl<R: BufRead> Iterator for LogReader<R> {
    type Item = std::result::Result<LoggedFrame, ReadLogError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let text = match self.lines.next()? {
                Ok(text) => text,
                Err(error) => return Some(Err(error.into())),
            };
            self.line += 1;

            if text.starts_with('(') {
                return Some(text.parse().map_err(|error| ReadLogError::Line {
                    line: self.line,
                    error,
                }));
            }
        }
    }
}

/// Writes the events of the interface to a log and counts them.
pub struct LogWriter<W> {
    output: W,
    /// Frames written.
    pub frames: u64,
    /// Frames the interface reported lost in overrun events.
    pub lost: u64,
    pub bus_errors: u64,
    /// USB packets with a part that did not decode. Its frames are missing.
    pub corrupt_packets: u64,
}

impl<W: Write> LogWriter<W> {
    pub const fn new(output: W) -> Self {
        Self {
            output,
            frames: 0,
            lost: 0,
            bus_errors: 0,
            corrupt_packets: 0,
        }
    }

    pub fn write(&mut self, timed: &TimedEvent) -> std::io::Result<()> {
        let time_us = timed.time_us;
        match timed.event {
            BusEvent::Frame { frame, .. } => {
                writeln!(self.output, "{}", LoggedFrame { time_us, frame })?;
                self.frames += 1;
                return Ok(());
            }
            BusEvent::Overrun { lost, .. } => self.lost += u64::from(lost),
            BusEvent::BusError { .. } => self.bus_errors += 1,
            BusEvent::BusState { .. } => {}
        }
        let event = timed.event.without_timestamp();
        writeln!(self.output, "# {} {event}", LogTime(time_us))
    }

    /// Gives what has been written to the output.
    pub fn flush(&mut self) -> std::io::Result<()> {
        self.output.flush()
    }

    /// Writes every event from `device` until `stop` finishes, and then the
    /// events that have already arrived. A corrupt packet gives a line with
    /// `#` and the recording goes on. Any other error ends it. The log is
    /// whole when this returns, also after an error.
    pub async fn record<T: Transport>(
        &mut self,
        device: &mut UsbCanDevice<T>,
        stop: impl Future,
    ) -> Result<()> {
        let recorded = self.record_until(device, stop).await;
        self.flush()?;
        recorded
    }

    fn write_received(&mut self, event: Result<TimedEvent>) -> Result<()> {
        match event {
            Ok(event) => self.write(&event)?,
            Err(Error::Unpack(error)) => {
                self.corrupt_packets += 1;
                writeln!(self.output, "# Corrupt packet: {error}")?;
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    async fn record_until<T: Transport>(
        &mut self,
        device: &mut UsbCanDevice<T>,
        stop: impl Future,
    ) -> Result<()> {
        let mut stop = pin!(stop);
        loop {
            tokio::select! {
                // A busy bus must not keep the recording from stopping.
                biased;
                _ = &mut stop => break,
                event = device.receive_timed() => self.write_received(event)?,
            }
        }
        // At most what the library held, so that this ends on a busy bus.
        for _ in 0..crate::EVENT_QUEUE_LIMIT {
            match device.try_receive_timed() {
                Some(event) => self.write_received(event)?,
                None => break,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
