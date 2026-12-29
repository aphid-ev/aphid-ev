//! Compares the auxiliary contacts of the main contactors with the outputs.
//!
//! Safety-relevant: this finds a welded contactor before any other contactor
//! closes. The `contactors` wiki page has the rules under "Auxiliary
//! contacts".

use can2::Contactors;
use ecu_core::{Duration, Instant, Timeout};

/// How long after a change of an output the contacts are read. A contactor
/// needs at most 25 ms to close and 10 ms to open.
pub const SETTLE: Duration = Duration::from_millis(40);

/// The two main contactors, true for closed. As a reading it has the
/// auxiliary contacts, which are closed while the main contacts are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MainContacts {
    pub negative: bool,
    pub positive: bool,
}

/// The precharge contactor has no auxiliary contact.
impl From<Contactors> for MainContacts {
    fn from(contactors: Contactors) -> Self {
        Self {
            negative: contactors.negative,
            positive: contactors.positive,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The contactors are moving.
    Waiting(Timeout),
    /// The binary has been asked for a reading, and has not given a valid
    /// one.
    Reading,
    /// The contacts have been read since the last change.
    Done,
}

/// What one step of the check gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactReport {
    /// A contact does not agree with its output, or none has been read yet.
    pub mismatch: bool,
    /// Read the contacts before the next step.
    pub read: bool,
}

/// Reads the contacts at the start and after each change of a main output.
#[derive(Debug, Clone)]
pub struct ContactCheck {
    state: State,
    /// The outputs since the last step.
    outputs: MainContacts,
    mismatch: bool,
}

impl ContactCheck {
    /// The check of a BMS that starts at `now` with every output open.
    pub const fn new(now: Instant) -> Self {
        Self {
            state: State::Waiting(Timeout::started(now, Duration::ZERO)),
            outputs: MainContacts {
                negative: false,
                positive: false,
            },
            mismatch: true,
        }
    }

    /// Runs one step at `now`. `outputs` is how the contactors are driven
    /// from now on, and `contacts` a valid reading since the last step.
    pub fn step(
        &mut self,
        now: Instant,
        outputs: MainContacts,
        contacts: Option<MainContacts>,
    ) -> ContactReport {
        let reading = contacts.filter(|_| self.state == State::Reading);
        if let Some(contacts) = reading {
            self.mismatch = contacts != self.outputs;
        }

        self.state = if outputs != self.outputs {
            State::Waiting(Timeout::started(now, SETTLE))
        } else {
            match self.state {
                State::Waiting(wait) if wait.is_expired(now) => State::Reading,
                State::Reading if reading.is_some() => State::Done,
                state => state,
            }
        };
        self.outputs = outputs;

        ContactReport {
            mismatch: self.mismatch,
            read: self.state == State::Reading,
        }
    }
}

#[cfg(test)]
mod tests;
