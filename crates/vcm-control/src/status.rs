//! The turn of the messages on Aphid-CAN that no reaction depends on: those for the
//! display and for the manager.
//!
//! The VCM sends at most one of them in each step. The contactor command of a step
//! then has at most this one and an answer to the service tool ahead of it.

use aphid_can::AliveCounter;
use strum::EnumCount;

/// A message of the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumCount)]
pub(crate) enum Status {
    State,
    Motion,
    Accelerator,
    Supervisor,
    Voltages,
    Loads,
    Fault,
}

/// What each step sends. The turn starts again after 200 ms.
///
/// The free places at 1, 6, 11 and 16 are for the vehicle status, and the one at 9
/// is for the trip status.
const TURN: [Option<Status>; 20] = [
    Some(Status::Motion),
    None,
    Some(Status::State),
    Some(Status::Supervisor),
    Some(Status::Fault),
    Some(Status::Motion),
    None,
    Some(Status::Accelerator),
    Some(Status::Voltages),
    None,
    Some(Status::Motion),
    None,
    Some(Status::State),
    Some(Status::Supervisor),
    None,
    Some(Status::Motion),
    None,
    Some(Status::Accelerator),
    Some(Status::Loads),
    None,
];

/// Where the turn is, and the alive counter of each message.
#[derive(Debug, Clone)]
pub(crate) struct StatusTurn {
    step: usize,
    counters: [AliveCounter; Status::COUNT],
}

impl StatusTurn {
    pub(crate) const fn new() -> Self {
        Self {
            step: 0,
            counters: [AliveCounter::new(0); Status::COUNT],
        }
    }

    /// Runs every step. Gives the message to send in this one, with its counter.
    pub(crate) fn next(&mut self) -> Option<(Status, AliveCounter)> {
        let status = TURN.get(self.step).copied().flatten();
        self.step = (self.step + 1) % TURN.len();
        let status = status?;
        let next = self.counters.get_mut(status as usize)?;
        let counter = *next;
        *next = counter.next();
        Some((status, counter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP_MS: usize = 10;

    /// The steps in which `status` is sent, over three turns.
    fn steps(status: Status) -> Vec<(usize, AliveCounter)> {
        let mut turn = StatusTurn::new();
        (0..3 * TURN.len())
            .filter_map(|step| match turn.next() {
                Some((sent, counter)) if sent == status => Some((step, counter)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_message_has_its_period_and_its_own_counter() {
        for (status, period) in [
            (Status::State, aphid_can::VCM_STATE_PERIOD_MS),
            (Status::Motion, aphid_can::VCM_MOTION_PERIOD_MS),
            (Status::Accelerator, aphid_can::VCM_ACCELERATOR_PERIOD_MS),
            (Status::Supervisor, aphid_can::VCM_SUPERVISOR_PERIOD_MS),
            (Status::Voltages, aphid_can::VCM_VOLTAGES_PERIOD_MS),
            (Status::Loads, aphid_can::VCM_LOADS_PERIOD_MS),
            (Status::Fault, aphid_can::FAULT_STATUS_PERIOD_MS),
        ] {
            let steps = steps(status);
            assert_eq!(
                steps.len(),
                3 * TURN.len() * STEP_MS / period as usize,
                "{status:?}"
            );
            for pair in steps.windows(2) {
                let [(first, counter), (second, next)] = pair else {
                    unreachable!()
                };
                assert_eq!((second - first) * STEP_MS, period as usize, "{status:?}");
                assert_eq!(*next, counter.next());
            }
        }
    }

    /// The vehicle status every 50 ms and the trip status every 200 ms.
    #[test]
    fn the_messages_for_the_display_have_free_places() {
        for step in [1, 6, 11, 16, 9] {
            assert_eq!(TURN[step], None, "{step}");
        }
    }
}
