//! The part of the VCM that the BMS controllers need: it closes the
//! contactors, keeps them closed and keeps the car within the current limits.
//!
//! This is not `vcm-control`, and not a test of it. It leaves out the checks
//! for welded contactors, and never clears a trip. It starts again by itself after an open request or a block, where
//! the car waits for the next key cycle.

use aphid_can::{
    Bms, BmsMeasurements, BmsState, BmsStatus, CellExtremes, CellVoltage, ContactorCommand,
    Contactors, CurrentLimit, Feed, Message, Numbered, RearContactors,
};
use ecu_core::{Duration, Instant, Millivolts};

use crate::bus::{Bus, Sender};
use crate::load::Limits;

/// How long a BMS may be silent.
const TIMEOUT: Duration = Duration::from_millis(100);
/// How old the cell extremes may be.
const EXTREMES_TIMEOUT: Duration = Duration::from_millis(500);
/// How long the contactors are open before a close. The front BMS measures
/// the offset of the current in this time.
const OPEN_TIME: Duration = Duration::from_millis(500);
/// How long each step of the sequence takes.
const SETTLE: Duration = Duration::from_millis(100);
/// The current below which the contactors open on an open request, in 0.1 A,
/// and how long it waits for that.
const UNLOADED: u16 = 50;
const UNLOAD_TIME: Duration = Duration::from_secs(1);
/// The precharge is complete below this difference.
const PRECHARGED: Millivolts = Millivolts::new(10_000);

/// A step of the closing sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Open,
    /// Everything but the positive side of the front pack.
    Prepare,
    Precharge,
    /// The front positive, with the precharge contactor still on.
    Positive,
    Closed,
}

impl Step {
    fn command(self) -> ContactorCommand {
        let closed = self != Self::Open;
        ContactorCommand {
            front: Contactors {
                negative: closed,
                positive: matches!(self, Self::Positive | Self::Closed),
                precharge: matches!(self, Self::Precharge | Self::Positive),
            },
            rear: RearContactors {
                negative: closed,
                positive: closed,
            },
            ..ContactorCommand::default()
        }
    }
}

/// The simulated VCM.
#[derive(Debug, Clone)]
pub struct Vcm {
    step: Step,
    /// When the step began.
    since: Instant,
    front: Feed<BmsStatus>,
    rear: Feed<BmsStatus>,
    /// Of the front and the rear pack.
    extremes: [Feed<CellExtremes>; 2],
    /// Those of the front pack.
    measurements: BmsMeasurements,
    /// Since when a BMS has made an open request.
    requested: Option<Instant>,
    sender: Sender,
}

impl Vcm {
    pub fn new(now: Instant) -> Self {
        Self {
            step: Step::Open,
            since: now,
            front: Feed::new(now, None, TIMEOUT),
            rear: Feed::new(now, None, TIMEOUT),
            extremes: [Feed::new(now, None, EXTREMES_TIMEOUT); 2],
            measurements: BmsMeasurements::default(),
            requested: None,
            sender: Sender::default(),
        }
    }

    /// Whether the sequence is complete, so that the car can take current.
    pub fn is_closed(&self) -> bool {
        self.step == Step::Closed
    }

    /// The lower limits of the two packs. Zero when one has not reported.
    pub fn limits(&self, now: Instant) -> Limits {
        let lower = |limit: fn(&BmsStatus) -> CurrentLimit| {
            let [front, rear] = [&self.front, &self.rear]
                .map(|feed| feed.latest(now).map_or(CurrentLimit::ZERO, limit));
            f64::from(front.min(rear).as_deciamperes()) / 10.0
        };
        Limits {
            discharge: lower(|status| status.discharge_limit),
            charge: lower(|status| status.charge_limit),
        }
    }

    pub fn receive(&mut self, now: Instant, received: Numbered<Message>) {
        let Numbered { message, counter } = received;
        match message {
            Message::BmsStatus(bms, message) => {
                let feed = match bms {
                    Bms::Front => &mut self.front,
                    Bms::Rear => &mut self.rear,
                };
                feed.receive(now, Numbered { message, counter });
            }
            Message::CellExtremes(bms, message) => {
                let [front, rear] = &mut self.extremes;
                let feed = match bms {
                    Bms::Front => front,
                    Bms::Rear => rear,
                };
                feed.receive(now, Numbered { message, counter });
            }
            Message::BmsMeasurements(Bms::Front, measurements) => {
                self.measurements = measurements;
            }
            _ => {}
        }
    }

    fn is_precharged(&self) -> bool {
        match (self.measurements.stack, self.measurements.output) {
            (Some(stack), Some(output)) => {
                Millivolts::from(stack).abs_diff(output.into()) < PRECHARGED
            }
            _ => false,
        }
    }

    /// Whether the contactors have to open at `now` because of an open
    /// request. While they are closed, the current falls first.
    fn follows_request(&mut self, now: Instant) -> bool {
        let requested = [&self.front, &self.rear].into_iter().any(|feed| {
            feed.latest(now)
                .is_some_and(|status| status.open_request.is_some())
        });
        if !requested {
            self.requested = None;
            return false;
        }
        let since = *self.requested.get_or_insert(now);
        let current = self.measurements.current;

        self.step != Step::Closed
            || current.is_some_and(|current| current.as_deciamperes().unsigned_abs() < UNLOADED)
            || now - since >= UNLOAD_TIME
    }

    /// The lowest cell of both packs, which is the target of the balancing.
    /// `None` while it is not known.
    fn lowest_cell(&self, now: Instant) -> Option<CellVoltage> {
        let [front, rear] = self
            .extremes
            .each_ref()
            .map(|feed| feed.latest(now)?.min_voltage);
        Some(front?.min(rear?))
    }

    /// Runs one step at `now` and sends the command. The cells are balanced
    /// while the charge `cable` is connected.
    pub fn step(&mut self, now: Instant, cable: bool, bus: &mut Bus) {
        let following = [&self.front, &self.rear].into_iter().all(|feed| {
            feed.latest(now)
                .is_some_and(|status| status.state == BmsState::Following)
        });
        let open = self.follows_request(now) || !following;
        let elapsed = now - self.since;

        let next = match self.step {
            _ if open => Step::Open,
            Step::Open if elapsed >= OPEN_TIME => Step::Prepare,
            Step::Prepare if elapsed >= SETTLE => Step::Precharge,
            Step::Precharge if elapsed >= SETTLE && self.is_precharged() => Step::Positive,
            Step::Positive if elapsed >= SETTLE => Step::Closed,
            step => step,
        };
        if next != self.step {
            self.step = next;
            self.since = now;
        }

        let command = ContactorCommand {
            balance_to: self.lowest_cell(now).filter(|_| cable),
            ..self.step.command()
        };
        self.sender.send(bus, Message::ContactorCommand(command));
    }
}
