//! Whether the contactor outputs follow the commands of the VCM.
//!
//! Safety-relevant: a BMS that closes its contactors in the middle of a
//! sequence connects the pack without precharge. The `contactors` wiki page
//! has the rules and the states under "BMS rules".

use can2::{BlockReason, Bms, BmsState, ContactorCommand, Contactors, Feed, Numbered, TripReason};
use ecu_core::{Duration, Instant, Millivolts};

use crate::inputs::PackVoltages;
use crate::measurements::Freshness;

/// How long the outputs follow the last command after it arrived.
pub const COMMAND_TIMEOUT: Duration = Duration::from_millis(100);

/// How far apart the voltages on the two sides of the contactors may be when
/// the front pack closes. Wider than the 10 V at which the VCM closes it, so
/// that the two measurements do not have to agree exactly.
pub const MAX_CLOSING_DIFFERENCE: Millivolts = Millivolts::new(20_000);

/// What the outputs depend on in one step, besides the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conditions {
    /// The coils have their supply from the VCM.
    pub safe_power: bool,
    /// The state of all measurements together. The two voltages below are
    /// not among them.
    pub measurements: Freshness,
    pub voltages: PackVoltages,
    /// The limit that a cell or the current is outside of now. `None` once
    /// the cause has gone.
    pub trip: Option<TripReason>,
}

impl Conditions {
    /// Whether the DC link has been charged, as far as the pack can tell.
    /// An open circuit outside the pack looks the same, and only the VCM
    /// finds that.
    fn is_precharged(&self) -> bool {
        match (self.voltages.stack, self.voltages.output) {
            (Some(stack), Some(output)) => stack.abs_diff(output) <= MAX_CLOSING_DIFFERENCE,
            _ => false,
        }
    }
}

/// The state of a BMS and its contactor outputs.
#[derive(Debug, Clone)]
pub struct ContactorControl {
    bms: Bms,
    state: BmsState,
    commands: Feed<ContactorCommand>,
    outputs: Contactors,
}

impl ContactorControl {
    /// The control of `bms` as it starts at `now`, blocked and with every
    /// output open. It takes nothing that was stored, so that no reset can
    /// close a contactor.
    pub const fn new(now: Instant, bms: Bms) -> Self {
        Self {
            bms,
            state: BmsState::Blocked(BlockReason::Started),
            commands: Feed::new(now, None, COMMAND_TIMEOUT),
            outputs: Contactors::OPEN,
        }
    }

    pub const fn state(&self) -> BmsState {
        self.state
    }

    /// The outputs as the last step left them.
    pub const fn outputs(&self) -> Contactors {
        self.outputs
    }

    /// Runs one step at `now`, with the newest command since the last one.
    /// Returns the outputs to drive.
    pub fn step(
        &mut self,
        now: Instant,
        command: Option<Numbered<ContactorCommand>>,
        conditions: Conditions,
    ) -> Contactors {
        let new = command.filter(|command| self.commands.receive(now, *command));
        let commanded = self
            .commands
            .latest(now)
            .map(|command| command.contactors(self.bms));

        self.state = self.next_state(new.map(|new| new.message), commanded, conditions);
        self.outputs = match self.state {
            BmsState::Following => commanded.unwrap_or(Contactors::OPEN),
            BmsState::Blocked(_) | BmsState::Tripped(_) => Contactors::OPEN,
        };
        self.outputs
    }

    /// Whether `commanded` connects the front pack, which was not connected
    /// before. The rear pack closes while the front one is open, so no
    /// current flows then and it needs no precharge.
    fn connects_front(&self, commanded: Contactors) -> bool {
        self.bms == Bms::Front && commanded.is_closed() && !self.outputs.is_closed()
    }

    /// The state after a step in which the command `new` arrived.
    /// `commanded` is `None` when the command has been lost.
    fn next_state(
        &self,
        new: Option<ContactorCommand>,
        commanded: Option<Contactors>,
        conditions: Conditions,
    ) -> BmsState {
        // The command has to arrive in this step. An older one with every
        // output open says nothing about where the VCM is in its sequence.
        let release = new
            .filter(ContactorCommand::is_open)
            .filter(|_| conditions.measurements == Freshness::Valid);

        match self.state {
            BmsState::Following => match (conditions.trip, commanded) {
                (Some(reason), _) => BmsState::Tripped(reason),
                (None, None) => BmsState::Blocked(BlockReason::CommandLost),
                (None, Some(contactors)) if !contactors.is_open() && !conditions.safe_power => {
                    BmsState::Blocked(BlockReason::SafePowerLost)
                }
                (None, Some(contactors))
                    if self.connects_front(contactors) && !conditions.is_precharged() =>
                {
                    BmsState::Blocked(BlockReason::NotPrecharged)
                }
                (None, Some(_)) => BmsState::Following,
            },
            BmsState::Blocked(reason) => match conditions.trip {
                Some(trip) => BmsState::Tripped(trip),
                None if release.is_some() => BmsState::Following,
                None => BmsState::Blocked(reason),
            },
            // The first reason stays, because it caused what came after it.
            BmsState::Tripped(reason) => {
                if conditions.trip.is_none() && release.is_some_and(|command| command.fault_clear) {
                    BmsState::Following
                } else {
                    BmsState::Tripped(reason)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
