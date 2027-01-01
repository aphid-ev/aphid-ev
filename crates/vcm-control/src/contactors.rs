//! The sequence that closes and opens the main contactors of both packs.
//!
//! Safety-relevant: a front positive contactor that closes before the DC link
//! is charged welds, and so may one that opens under load. The `contactors`
//! wiki page has every step with its wait and its check.

use aphid_can::vcm::ContactorStep;
use aphid_can::{
    BlockReason, BmsMeasurements, BmsState, BmsStatus, ContactorCommand, Contactors, RearContactors,
};
use ecu_core::{Debounce, Duration, Fraction, Instant, Milliamperes, Millivolts, Timeout};

use crate::fault::{Fault, Faults, Reaction};

/// How long both BMS controllers have after wake to report and to pass every
/// check.
pub const WAKE_TIMEOUT: Duration = Duration::from_millis(500);
/// How long every contactor is open before a close, after both BMS controllers
/// are ready. Each one measures the offset of its current then, which takes
/// 300 ms.
pub const OFFSET_TIME: Duration = Duration::from_millis(300);
/// How long both BMS controllers have to see safe power after the request, and
/// to see it gone after the release.
pub const SAFE_POWER_TIMEOUT: Duration = Duration::from_millis(100);
/// The main MCU reads safe power as gone below this, a proposal. It is far below
/// the 9.8 V that a contactor needs to close.
pub const SAFE_POWER_OFF: Millivolts = Millivolts::new(2_000);
/// How long one contactor of each pack is closed before the weld check.
pub const WELD_CHECK_TIME: Duration = Duration::from_millis(100);
/// How long every contactor is open between two steps that close different
/// ones. Without it, a contactor that opens slowly overlaps with the next one,
/// and the packs are connected without precharge.
pub const OPEN_TIME: Duration = Duration::from_millis(50);
/// How long the voltages settle after a contactor has closed or opened in the
/// steps that connect the packs.
pub const SETTLE_TIME: Duration = Duration::from_millis(50);
/// How long the precharge may take.
pub const PRECHARGE_TIMEOUT: Duration = Duration::from_millis(500);
/// When `V_out` of the front pack has to have reached [`HALF_CHARGED`].
pub const SHORT_CHECK_TIME: Duration = Duration::from_millis(100);
/// How long the precharge resistor cools after a failed precharge.
pub const PRECHARGE_REST: Duration = Duration::from_secs(30);
/// How many times a failed precharge is tried again.
pub const PRECHARGE_RETRIES: u8 = 2;
/// How long after the last step of a close the auxiliary contacts are checked.
pub const CONTACT_CHECK_TIME: Duration = Duration::from_millis(100);
/// How long a controlled open waits for the current to fall.
pub const UNLOAD_TIMEOUT: Duration = Duration::from_secs(1);
/// How long `V_out` may be wrong while closed. A BMS needs 50 ms to store that
/// its lead is broken, so the contactors must not open sooner.
pub const OUTPUT_FAULT_TIME: Duration = Duration::from_millis(100);
/// How long `V_link` and the voltages of the packs may differ while closed.
pub const DISAGREEMENT_TIME: Duration = Duration::from_secs(1);

/// `V_out` of a pack that is not connected is below this. A higher voltage
/// means that a contactor has welded.
pub const WELD_LIMIT: Millivolts = Millivolts::new(20_000);
/// How far apart `V_out` and `V_stack` of a closed pack may be.
pub const CLOSED_DIFFERENCE: Millivolts = Millivolts::new(5_000);
/// `V_stack` minus `V_out` of the front pack is below this after the
/// precharge. It is less than 1 A through the resistor.
pub const PRECHARGED_DIFFERENCE: Millivolts = Millivolts::new(10_000);
/// How far `V_link` may be from the voltages of the packs after the precharge.
pub const PRECHARGED_LINK_DIFFERENCE: Millivolts = Millivolts::new(15_000);
/// How far `V_link` may be from the voltages of the packs while closed.
pub const LINK_DIFFERENCE: Millivolts = Millivolts::new(20_000);
/// The part of `V_stack` that `V_out` of the front pack reaches within
/// [`SHORT_CHECK_TIME`] unless the HV bus has a short circuit.
pub const HALF_CHARGED: Fraction = Fraction::from_percent(50);
/// The contactors open without load below this current.
pub const UNLOADED_CURRENT: Milliamperes = Milliamperes::new(5_000);

/// The last messages from a BMS that is present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pack {
    pub status: BmsStatus,
    pub measurements: BmsMeasurements,
}

impl Pack {
    fn stack(&self) -> Option<Millivolts> {
        self.measurements.stack.map(Millivolts::from)
    }

    fn output(&self) -> Option<Millivolts> {
        self.measurements.output.map(Millivolts::from)
    }

    fn is_following(&self) -> bool {
        self.status.state == BmsState::Following
    }

    /// Whether a main contactor has welded, with every output open. A BMS that
    /// has just started reports a mismatch until it has read the contacts, and
    /// it is blocked then.
    fn has_welded_contact(&self) -> bool {
        self.is_following() && self.status.contact_mismatch
    }

    /// Whether the pack passes every check that a close needs, with every
    /// output open.
    fn is_ready(&self) -> bool {
        self.is_following() && self.wake_faults(Fault::BmsBlocked).is_empty()
    }

    /// Why the pack is not ready. `blocked` is the fault for a BMS that does
    /// not follow the commands.
    fn wake_faults(&self, blocked: Fault) -> Faults {
        let mut faults = self.requests().union(self.connection_faults());
        faults.raise_if(blocked, matches!(self.status.state, BmsState::Blocked(_)));
        faults.raise_if(Fault::SafePowerStuck, self.status.safe_power);
        faults.raise_if(Fault::StackVoltage, self.status.stack_voltage_fault);
        faults.raise_if(Fault::WeldedContactor, self.has_welded_contact());
        faults
    }

    /// What the BMS itself wants to open the contactors for.
    fn requests(&self) -> Faults {
        let mut faults = Faults::new();
        faults.raise_if(
            Fault::BmsTrip,
            matches!(self.status.state, BmsState::Tripped(_)),
        );
        faults.raise_if(Fault::BmsOpenRequest, self.status.open_request.is_some());
        faults
    }

    /// The fault of a pack that should not be connected to its terminals.
    fn connection_faults(&self) -> Faults {
        match self.output() {
            None => Faults::only(Fault::VoltageUnknown),
            Some(output) if output >= WELD_LIMIT => Faults::only(Fault::WeldedContactor),
            Some(_) => Faults::new(),
        }
    }

    /// The fault of a pack with one main contactor closed.
    fn weld_faults(&self) -> Faults {
        let mut faults = self.connection_faults();
        faults.raise_if(Fault::WeldedContactor, self.status.contact_mismatch);
        faults
    }

    /// The fault of a pack that is connected to its terminals.
    fn output_faults(&self) -> Faults {
        match (self.stack(), self.output()) {
            (Some(stack), Some(output)) if stack - output <= CLOSED_DIFFERENCE => Faults::new(),
            (Some(_), Some(_)) => Faults::only(Fault::OutputBelowStack),
            _ => Faults::only(Fault::VoltageUnknown),
        }
    }

    /// The fault of a pack that a close has just connected. Its two voltages
    /// have to agree in both directions.
    fn closing_faults(&self) -> Faults {
        let mut faults = self.output_faults();
        faults.raise_if(
            Fault::OutputBelowStack,
            self.stack()
                .zip(self.output())
                .is_some_and(|(stack, output)| stack.abs_diff(output) > CLOSED_DIFFERENCE),
        );
        faults
    }

    /// Whether the current is known and low enough to open without load.
    fn is_unloaded(&self) -> bool {
        self.measurements.current.is_some_and(|current| {
            Milliamperes::from(current).unsigned_abs() < UNLOADED_CURRENT.unsigned_abs()
        })
    }
}

/// What the sequence depends on in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// The key or the charge cable wants the contactors closed.
    pub close_requested: bool,
    /// A message of the supervisor counts, so it can be asked for safe power.
    pub supervisor_present: bool,
    /// The main MCU itself measures safe power. The message of the supervisor does
    /// not count here, because the two MCUs may have different link versions.
    pub safe_power: bool,
    /// `None` while the BMS is not present, which has a fault of its own.
    pub front: Option<Pack>,
    pub rear: Option<Pack>,
    /// `V_link` from the inverter. `None` while the inverter is not present.
    pub link: Option<Millivolts>,
}

impl Conditions {
    /// The faults that `check` finds in the packs that are present.
    fn faults_of(&self, check: impl Fn(&Pack) -> Faults) -> Faults {
        [&self.front, &self.rear]
            .into_iter()
            .flatten()
            .map(check)
            .fold(Faults::new(), Faults::union)
    }

    /// Whether both packs are present and pass `check`.
    fn both(&self, check: impl Fn(&Pack) -> bool) -> bool {
        self.front.as_ref().is_some_and(&check) && self.rear.as_ref().is_some_and(&check)
    }

    /// The difference between `V_link` and `V_out` of both packs together.
    fn link_difference(&self) -> Option<Millivolts> {
        let packs = self.front?.output()? + self.rear?.output()?;
        Some(self.link?.abs_diff(packs))
    }

    /// Whether the voltages of both packs show that the DC link is empty, with
    /// the contactors open.
    pub fn is_discharged(&self) -> bool {
        self.both(|pack| pack.output().is_some_and(|output| output < WELD_LIMIT))
    }

    /// Whether the DC link has been charged.
    fn is_precharged(&self) -> bool {
        let Some((stack, output)) = self
            .front
            .and_then(|front| Some((front.stack()?, front.output()?)))
        else {
            return false;
        };
        stack - output < PRECHARGED_DIFFERENCE
            && self
                .link_difference()
                .is_some_and(|difference| difference <= PRECHARGED_LINK_DIFFERENCE)
    }

    /// Whether the DC link takes charge, which it does not in a short circuit.
    fn is_half_charged(&self) -> bool {
        self.front
            .and_then(|front| Some(front.output()? >= front.stack()? * HALF_CHARGED))
            .unwrap_or(false)
    }
}

/// The step that the sequence is at, in the order of the wiki page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Both BMS controllers start and are checked.
    Waking,
    /// Every contactor is open, and a close may start.
    Open,
    /// The supervisor has been asked for safe power.
    Enabling,
    /// The negative contactors are closed. A voltage means that a positive one
    /// has welded.
    CheckingPositives,
    /// Every contactor is open until the negative ones have released.
    OpeningNegatives,
    /// The positive contactors are closed. A voltage means that a negative one
    /// has welded.
    CheckingNegatives,
    /// Every contactor is open until the positive ones have released.
    OpeningPositives,
    /// Everything is closed but the front positive.
    ClosingRear,
    /// The DC link charges through the resistor.
    Precharging {
        /// Expires when the link has to be half charged.
        short_check: Timeout,
    },
    /// The front positive is closed in parallel with the precharge contactor.
    ClosingFront,
    /// The precharge contactor is open again.
    OpeningPrecharge,
    /// The car may take current.
    Closed,
    /// The contactors are still closed, and the torque and the charge current
    /// are zero.
    Unloading,
    /// Every contactor is commanded open, and safe power has been released.
    Opening,
    /// Every contactor stays open until the next key cycle.
    Fault,
}

/// The step as the VCM sends it in its live data.
impl From<State> for ContactorStep {
    fn from(state: State) -> Self {
        match state {
            State::Waking => Self::Waking,
            State::Open => Self::Open,
            State::Enabling => Self::Enabling,
            State::CheckingPositives => Self::CheckingPositives,
            State::OpeningNegatives => Self::OpeningNegatives,
            State::CheckingNegatives => Self::CheckingNegatives,
            State::OpeningPositives => Self::OpeningPositives,
            State::ClosingRear => Self::ClosingRear,
            State::Precharging { .. } => Self::Precharging,
            State::ClosingFront => Self::ClosingFront,
            State::OpeningPrecharge => Self::OpeningPrecharge,
            State::Closed => Self::Closed,
            State::Unloading => Self::Unloading,
            State::Opening => Self::Opening,
            State::Fault => Self::Fault,
        }
    }
}

impl State {
    /// How long the state waits before its check, or at most for its condition.
    /// Zero for a state that does not wait.
    const fn period(self) -> Duration {
        match self {
            Self::Waking => WAKE_TIMEOUT,
            Self::Open => OFFSET_TIME,
            // Opening always takes this long. Safe power that was asked for just
            // before may still come on, and the contacts are read after 40 ms.
            Self::Enabling | Self::Opening => SAFE_POWER_TIMEOUT,
            Self::CheckingPositives | Self::CheckingNegatives => WELD_CHECK_TIME,
            Self::OpeningNegatives | Self::OpeningPositives => OPEN_TIME,
            Self::ClosingRear | Self::ClosingFront | Self::OpeningPrecharge => SETTLE_TIME,
            Self::Precharging { .. } => PRECHARGE_TIMEOUT,
            Self::Closed => CONTACT_CHECK_TIME,
            Self::Unloading => UNLOAD_TIMEOUT,
            Self::Fault => Duration::ZERO,
        }
    }

    /// The outputs of the front and the rear pack.
    fn contactors(self) -> (Contactors, RearContactors) {
        const NEGATIVE: Contactors = Contactors {
            negative: true,
            ..Contactors::OPEN
        };
        const REAR: RearContactors = RearContactors {
            negative: true,
            positive: true,
        };

        match self {
            Self::Waking
            | Self::Open
            | Self::Enabling
            | Self::OpeningNegatives
            | Self::OpeningPositives
            | Self::Opening
            | Self::Fault => (Contactors::OPEN, RearContactors::default()),
            Self::CheckingPositives => (
                NEGATIVE,
                RearContactors {
                    negative: true,
                    positive: false,
                },
            ),
            Self::CheckingNegatives => (
                Contactors {
                    positive: true,
                    ..Contactors::OPEN
                },
                RearContactors {
                    negative: false,
                    positive: true,
                },
            ),
            Self::ClosingRear => (NEGATIVE, REAR),
            Self::Precharging { .. } => (
                Contactors {
                    precharge: true,
                    ..NEGATIVE
                },
                REAR,
            ),
            Self::ClosingFront => (
                Contactors {
                    negative: true,
                    positive: true,
                    precharge: true,
                },
                REAR,
            ),
            Self::OpeningPrecharge | Self::Closed | Self::Unloading => (
                Contactors {
                    positive: true,
                    ..NEGATIVE
                },
                REAR,
            ),
        }
    }

    /// Whether every contactor has opened.
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Waking | Self::Open | Self::Fault)
    }

    /// Whether the supervisor is asked for safe power.
    pub const fn needs_safe_power(self) -> bool {
        !matches!(
            self,
            Self::Waking | Self::Open | Self::Opening | Self::Fault
        )
    }

    /// What to send to both BMS controllers. A trip that is still there from
    /// before the key cycle is cleared at wake, if its cause has gone.
    pub fn command(self) -> ContactorCommand {
        let (front, rear) = self.contactors();
        ContactorCommand {
            front,
            rear,
            fault_clear: self == Self::Waking,
            balance_to: None,
        }
    }
}

/// The contactor sequence. A new one is made at every wake.
///
/// In each step, call [`ContactorSequence::check`], latch the faults that it
/// returns, and then call [`ContactorSequence::step`] with the reaction to all
/// latched faults.
#[derive(Debug, Clone)]
pub struct ContactorSequence {
    state: State,
    /// Runs for [`State::period`] from the start of the state.
    timer: Timeout,
    /// Since the last precharge that completed.
    failed_precharges: u8,
    /// Runs from the last failed precharge.
    precharge_rest: Option<Timeout>,
    output_fault: Debounce,
    disagreement: Debounce,
}

impl ContactorSequence {
    pub const fn new(now: Instant) -> Self {
        Self {
            state: State::Waking,
            timer: Timeout::started(now, WAKE_TIMEOUT),
            failed_precharges: 0,
            precharge_rest: None,
            output_fault: Debounce::new(false, OUTPUT_FAULT_TIME, Duration::ZERO),
            disagreement: Debounce::new(false, DISAGREEMENT_TIME, Duration::ZERO),
        }
    }

    pub const fn state(&self) -> State {
        self.state
    }

    /// The faults that the current state finds at `now`.
    pub fn check(&mut self, now: Instant, conditions: &Conditions) -> Faults {
        let expired = self.timer.is_expired(now);
        let closed = self.state == State::Closed;
        let output_faults = conditions.faults_of(Pack::output_faults);
        let output_fault = self
            .output_fault
            .update(now, closed && !output_faults.is_empty());
        let disagreement = self.disagreement.update(
            now,
            closed
                && conditions
                    .link_difference()
                    .is_some_and(|difference| difference > LINK_DIFFERENCE),
        );

        let mut faults = match self.state {
            State::Waking if expired => {
                let faults = |pack: Option<Pack>, blocked| {
                    pack.map_or(Faults::new(), |pack| pack.wake_faults(blocked))
                };
                faults(conditions.front, Fault::FrontBmsMissing)
                    .union(faults(conditions.rear, Fault::RearBmsMissing))
            }
            State::Open => {
                let mut faults = conditions.faults_of(|pack| {
                    let mut faults = Faults::new();
                    faults.raise_if(Fault::SafePowerStuck, pack.status.safe_power);
                    faults.raise_if(Fault::StackVoltage, pack.status.stack_voltage_fault);
                    faults.raise_if(Fault::WeldedContactor, pack.has_welded_contact());
                    faults
                });
                faults.raise_if(Fault::SafePowerStuck, conditions.safe_power);
                faults
            }
            State::Enabling if expired && !conditions.both(|pack| pack.status.safe_power) => {
                Faults::only(Fault::SafePowerMissing)
            }
            State::CheckingPositives | State::CheckingNegatives if expired => {
                conditions.faults_of(Pack::weld_faults)
            }
            State::ClosingRear if expired => conditions
                .rear
                .map_or(Faults::new(), |rear| rear.closing_faults()),
            State::Precharging { .. }
                if self.has_precharge_failed(now, conditions)
                    && self.failed_precharges >= PRECHARGE_RETRIES =>
            {
                Faults::only(Fault::PrechargeFailed)
            }
            State::OpeningPrecharge if expired => conditions
                .front
                .map_or(Faults::new(), |front| front.closing_faults()),
            State::Closed => {
                let mut faults = if output_fault {
                    output_faults
                } else {
                    Faults::new()
                };
                faults.raise_if(Fault::MeasurementDisagreement, disagreement);
                if expired {
                    faults.latch(conditions.faults_of(|pack| {
                        let mut faults = Faults::new();
                        faults.raise_if(Fault::AuxiliaryContactOpen, pack.status.contact_mismatch);
                        faults
                    }));
                }
                faults
            }
            State::Opening if expired => {
                let mut faults = conditions.faults_of(|pack| {
                    let mut faults = Faults::new();
                    faults.raise_if(Fault::SafePowerStuck, pack.status.safe_power);
                    faults.raise_if(Fault::WeldedContactor, pack.has_welded_contact());
                    faults
                });
                faults.raise_if(Fault::SafePowerStuck, conditions.safe_power);
                faults
            }
            _ => Faults::new(),
        };

        if self.state != State::Waking {
            faults.latch(conditions.faults_of(Pack::requests));
        }
        if self.state.needs_safe_power() {
            faults.latch(conditions.faults_of(|pack| self.lost_control(pack)));
        }
        faults
    }

    /// The fault of a BMS that has stopped following the sequence.
    fn lost_control(&self, pack: &Pack) -> Faults {
        match pack.status.state {
            BmsState::Blocked(BlockReason::SafePowerLost) => Faults::only(Fault::SafePowerLost),
            BmsState::Blocked(_) => Faults::only(Fault::BmsBlocked),
            _ if self.state != State::Enabling && !pack.status.safe_power => {
                Faults::only(Fault::SafePowerLost)
            }
            _ => Faults::new(),
        }
    }

    fn has_precharge_failed(&self, now: Instant, conditions: &Conditions) -> bool {
        match self.state {
            State::Precharging { short_check } if !conditions.is_precharged() => {
                self.timer.is_expired(now)
                    || short_check.is_expired(now) && !conditions.is_half_charged()
            }
            _ => false,
        }
    }

    /// Whether the resistor has cooled since the last failed precharge.
    fn may_precharge(&self, now: Instant) -> bool {
        self.precharge_rest.is_none_or(|rest| rest.is_expired(now))
    }

    /// Runs one step at `now`. `reaction` is that of all latched faults, those
    /// from [`ContactorSequence::check`] in this step included. Returns the new
    /// state, which the outputs follow from.
    pub fn step(
        &mut self,
        now: Instant,
        conditions: &Conditions,
        reaction: Option<Reaction>,
    ) -> State {
        let next = self.next_state(now, conditions, reaction);
        if next != self.state {
            if self.has_precharge_failed(now, conditions) {
                self.failed_precharges = self.failed_precharges.saturating_add(1);
                self.precharge_rest = Some(Timeout::started(now, PRECHARGE_REST));
            }
            if next == State::Closed {
                self.failed_precharges = 0;
                self.precharge_rest = None;
            }
            self.state = next;
            self.timer = Timeout::started(now, next.period());
        }
        self.state
    }

    fn next_state(
        &self,
        now: Instant,
        conditions: &Conditions,
        reaction: Option<Reaction>,
    ) -> State {
        let expired = self.timer.is_expired(now);
        let abandon = !conditions.close_requested || reaction >= Some(Reaction::NoClose);
        let refused = reaction.is_some_and(Reaction::refuses_close);

        match self.state {
            State::Waking | State::Open | State::Fault if refused => State::Fault,
            State::Waking if conditions.both(Pack::is_ready) => State::Open,
            State::Open
                if expired
                    && conditions.close_requested
                    && conditions.supervisor_present
                    && self.may_precharge(now)
                    && conditions.both(Pack::is_ready) =>
            {
                State::Enabling
            }
            State::Waking | State::Open | State::Fault => self.state,

            State::Closed | State::Unloading if reaction == Some(Reaction::ImmediateOpen) => {
                State::Opening
            }
            State::Closed
                if !conditions.close_requested || reaction == Some(Reaction::ControlledOpen) =>
            {
                State::Unloading
            }
            State::Closed => State::Closed,
            State::Unloading if expired || conditions.both(Pack::is_unloaded) => State::Opening,
            State::Unloading => State::Unloading,
            State::Opening if expired && refused => State::Fault,
            State::Opening if expired => State::Open,
            State::Opening => State::Opening,

            // A close in progress carries no load, so it opens at once.
            _ if abandon || self.has_precharge_failed(now, conditions) => State::Opening,
            State::Enabling if conditions.both(|pack| pack.status.safe_power) => {
                State::CheckingPositives
            }
            State::CheckingPositives if expired => State::OpeningNegatives,
            State::OpeningNegatives if expired => State::CheckingNegatives,
            State::CheckingNegatives if expired => State::OpeningPositives,
            State::OpeningPositives if expired => State::ClosingRear,
            State::ClosingRear if expired => State::Precharging {
                short_check: Timeout::started(now, SHORT_CHECK_TIME),
            },
            State::Precharging { .. } if conditions.is_precharged() => State::ClosingFront,
            State::ClosingFront if expired => State::OpeningPrecharge,
            State::OpeningPrecharge if expired => State::Closed,
            State::Enabling
            | State::CheckingPositives
            | State::OpeningNegatives
            | State::CheckingNegatives
            | State::OpeningPositives
            | State::ClosingRear
            | State::Precharging { .. }
            | State::ClosingFront
            | State::OpeningPrecharge => self.state,
        }
    }
}
