//! Compares the auxiliary contacts of the main contactors with the outputs.
//!
//! Safety-relevant: this finds a welded contactor before any other contactor
//! closes. The `contactors` wiki page has the rules under "Auxiliary
//! contacts".

use aphid_can::Contactors;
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
mod tests {
    use super::*;

    const OPEN: MainContacts = MainContacts {
        negative: false,
        positive: false,
    };
    const NEGATIVE: MainContacts = MainContacts {
        negative: true,
        positive: false,
    };
    const POSITIVE: MainContacts = MainContacts {
        negative: false,
        positive: true,
    };
    const CLOSED: MainContacts = MainContacts {
        negative: true,
        positive: true,
    };

    /// Steps a check every 10 ms and answers each reading it asks for.
    struct Bench {
        now: Instant,
        check: ContactCheck,
        last: ContactReport,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                now: Instant::ZERO,
                check: ContactCheck::new(Instant::ZERO),
                last: ContactReport {
                    mismatch: true,
                    read: false,
                },
            }
        }

        /// The contacts read `contacts`, `None` for a reading that failed.
        fn step(&mut self, outputs: MainContacts, contacts: Option<MainContacts>) -> ContactReport {
            self.now = self.now + Duration::from_millis(10);
            let answer = contacts.filter(|_| self.last.read);
            self.last = self.check.step(self.now, outputs, answer);
            self.last
        }

        /// How many milliseconds after now the report first has `mismatch`.
        fn time_to(
            &mut self,
            mismatch: bool,
            outputs: MainContacts,
            contacts: MainContacts,
        ) -> u32 {
            let start = self.now;
            while self.step(outputs, Some(contacts)).mismatch != mismatch {
                assert!(self.now - start < Duration::from_secs(1));
            }
            (self.now - start).as_millis()
        }
    }

    #[test]
    fn it_reports_a_mismatch_until_the_first_reading() {
        let mut bench = Bench::new();
        for _ in 0..10 {
            let expected = ContactReport {
                mismatch: true,
                read: true,
            };
            assert_eq!(bench.step(OPEN, None), expected);
        }

        let expected = ContactReport {
            mismatch: false,
            read: false,
        };
        assert_eq!(bench.step(OPEN, Some(OPEN)), expected);
        // It does not read again without a change.
        for _ in 0..100 {
            assert_eq!(bench.step(OPEN, Some(CLOSED)), expected);
        }
    }

    #[test]
    fn it_compares_each_contact_with_its_output() {
        let all = [OPEN, NEGATIVE, POSITIVE, CLOSED];
        for outputs in all {
            for contacts in all {
                let mut bench = Bench::new();
                for _ in 0..10 {
                    bench.step(outputs, Some(contacts));
                }
                assert_eq!(bench.last.mismatch, contacts != outputs);
            }
        }
    }

    /// The VCM looks 100 ms after the change.
    #[test]
    fn a_change_is_read_after_40_ms() {
        let mut bench = Bench::new();
        bench.time_to(false, OPEN, OPEN);
        bench.step(NEGATIVE, None);

        // The bit keeps its value while the contactor moves.
        for _ in 0..3 {
            let waiting = ContactReport {
                mismatch: false,
                read: false,
            };
            assert_eq!(bench.step(NEGATIVE, Some(OPEN)), waiting);
        }
        assert!(bench.step(NEGATIVE, Some(OPEN)).read);
        assert_eq!(bench.time_to(true, NEGATIVE, OPEN), 10);
    }

    #[test]
    fn a_second_change_starts_the_wait_again() {
        let mut bench = Bench::new();
        bench.time_to(false, OPEN, OPEN);
        bench.step(NEGATIVE, None);
        bench.step(NEGATIVE, None);
        bench.step(NEGATIVE, None);
        bench.step(CLOSED, None);

        for _ in 0..3 {
            assert!(!bench.step(CLOSED, None).read);
        }
        assert!(bench.step(CLOSED, None).read);
    }

    /// The answer to a reading comes in the step that changes the outputs. It
    /// belongs to the outputs from before.
    #[test]
    fn a_reading_from_before_a_change_is_compared_with_the_old_outputs() {
        let mut bench = Bench::new();
        assert!(bench.step(OPEN, None).read);

        let expected = ContactReport {
            mismatch: false,
            read: false,
        };
        assert_eq!(bench.step(CLOSED, Some(OPEN)), expected);
    }

    #[test]
    fn a_reading_that_nobody_asked_for_is_ignored() {
        let mut check = ContactCheck::new(Instant::ZERO);
        let report = check.step(Instant::from_millis(10), OPEN, Some(OPEN));
        assert!(report.mismatch);
    }

    #[test]
    fn the_precharge_contactor_has_no_contact() {
        let precharge = Contactors {
            precharge: true,
            ..Contactors::OPEN
        };
        assert_eq!(MainContacts::from(precharge), OPEN);
    }
}
