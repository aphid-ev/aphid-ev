//! The operating states, from the `vcm` wiki page, and how long the VCM holds
//! the car powered after the key is off. Charging is not here yet.

use aphid_can::Direction;
use ecu_core::{Duration, Instant, Timeout};
use vcm_common::link::MainState;

use crate::fault::Reaction;

/// How long after the contactors have opened the EV relay and the VCM's own
/// supply stay on at most, when the DC link does not discharge or its voltage
/// is not known.
pub const DISCHARGE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the operating state depends on in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VehicleConditions {
    /// The key is in RUN or START.
    pub key: bool,
    /// The key is in START.
    pub start: bool,
    /// The contactors are closed, and the car may take current.
    pub closed: bool,
    /// The reaction to all latched faults.
    pub reaction: Option<Reaction>,
}

impl VehicleConditions {
    /// Whether a latched fault keeps the car from entering ready mode.
    fn refuses_ready(&self) -> bool {
        self.reaction.is_some_and(Reaction::refuses_close)
    }

    /// Whether a latched fault ends ready mode. One that is only recorded lets
    /// the driver go on.
    fn has_failed(&self) -> bool {
        self.reaction.is_some_and(Reaction::stops_driving)
    }
}

/// The operating state without the selected direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    On {
        /// The driver has turned the key to START, and the car enters ready
        /// mode as soon as the contactors are closed.
        start_requested: bool,
    },
    Ready,
    Fault,
}

/// The operating state of the car.
#[derive(Debug, Clone)]
pub struct Vehicle {
    mode: Mode,
}

impl Vehicle {
    pub const fn new() -> Self {
        Self { mode: Mode::Off }
    }

    /// Runs one step. A key that is off and a fault act at once.
    pub fn step(&mut self, conditions: &VehicleConditions) {
        self.mode = match self.mode {
            _ if !conditions.key => Mode::Off,
            _ if conditions.has_failed() => Mode::Fault,
            Mode::Ready if conditions.closed => Mode::Ready,
            mode => {
                let requested = conditions.start
                    || matches!(
                        mode,
                        Mode::On {
                            start_requested: true
                        }
                    );
                let start_requested = requested && !conditions.refuses_ready();
                if start_requested && conditions.closed {
                    Mode::Ready
                } else {
                    Mode::On { start_requested }
                }
            }
        };
    }

    /// Whether the car is in ready mode or drives, so that the gear lever
    /// counts.
    pub fn is_ready(&self) -> bool {
        self.mode == Mode::Ready
    }

    /// Whether a service tool may shut the car down, for a reset or for the
    /// service mode. Never while the car is ready to drive.
    pub fn allows_shutdown(&self) -> bool {
        match self.mode {
            Mode::Off | Mode::On { .. } | Mode::Fault => true,
            Mode::Ready => false,
        }
    }

    /// The operating state with `direction` selected. The car drives in ready
    /// mode with a direction.
    pub fn state(&self, direction: Direction) -> MainState {
        match self.mode {
            Mode::Off => MainState::Off,
            Mode::On { .. } => MainState::On,
            Mode::Ready if direction == Direction::Neutral => MainState::Ready,
            Mode::Ready => MainState::Drive,
            Mode::Fault => MainState::Fault,
        }
    }
}

impl Default for Vehicle {
    fn default() -> Self {
        Self::new()
    }
}

/// Holds the VCM's supply and the EV relay on from wake until the car is
/// discharged after a key off.
///
/// The inverter discharges the DC link and reports its voltage only while the
/// relay is on. If the VCM slept before that, a key turned on soon after would
/// find the voltage of the link, which looks like a welded contactor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PowerHold {
    /// The key is on, or the contactors have not opened yet.
    On,
    /// The contactors are open, and the DC link discharges for at most
    /// [`DISCHARGE_TIMEOUT`].
    Discharging(Timeout),
    /// The VCM may sleep. A key turned on before it has switches everything on
    /// again.
    Released,
}

impl PowerHold {
    /// Runs one step. `open` is true while every contactor is open, and
    /// `discharged` while the voltages of both packs show an empty DC link.
    pub fn step(&mut self, now: Instant, key: bool, open: bool, discharged: bool) {
        *self = match self {
            _ if key || !open => Self::On,
            Self::Released => Self::Released,
            _ if discharged => Self::Released,
            Self::On => Self::Discharging(Timeout::started(now, DISCHARGE_TIMEOUT)),
            Self::Discharging(limit) if limit.is_expired(now) => Self::Released,
            Self::Discharging(limit) => Self::Discharging(*limit),
        };
    }

    pub fn is_on(&self) -> bool {
        *self != Self::Released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: VehicleConditions = VehicleConditions {
        key: true,
        start: false,
        closed: true,
        reaction: None,
    };
    const START: VehicleConditions = VehicleConditions { start: true, ..RUN };
    const KEY_OFF: VehicleConditions = VehicleConditions { key: false, ..RUN };

    const fn open(conditions: VehicleConditions) -> VehicleConditions {
        VehicleConditions {
            closed: false,
            ..conditions
        }
    }

    const fn with(reaction: Reaction, conditions: VehicleConditions) -> VehicleConditions {
        VehicleConditions {
            reaction: Some(reaction),
            ..conditions
        }
    }

    /// The state after `steps`, in neutral.
    fn after(steps: &[VehicleConditions]) -> MainState {
        let mut vehicle = Vehicle::new();
        for conditions in steps {
            vehicle.step(conditions);
        }
        vehicle.state(Direction::Neutral)
    }

    #[test]
    fn it_starts_off_and_the_key_turns_it_on() {
        assert_eq!(after(&[]), MainState::Off);
        assert_eq!(after(&[KEY_OFF]), MainState::Off);
        assert_eq!(after(&[open(RUN)]), MainState::On);
        assert_eq!(after(&[RUN, RUN]), MainState::On);
    }

    #[test]
    fn start_makes_it_ready_with_the_contactors_closed() {
        assert_eq!(after(&[RUN, START]), MainState::Ready);
        assert_eq!(after(&[RUN, START, RUN]), MainState::Ready);
        assert_eq!(after(&[open(START)]), MainState::On);
    }

    #[test]
    fn a_start_before_the_contactors_are_closed_is_remembered() {
        assert_eq!(after(&[open(START), open(RUN)]), MainState::On);
        assert_eq!(after(&[open(START), open(RUN), RUN]), MainState::Ready);
    }

    #[test]
    fn the_key_and_a_fault_make_it_forget_the_start() {
        assert_eq!(after(&[open(START), KEY_OFF, RUN]), MainState::On);
        // The fault is gone after a key cycle, which makes a new application.
        // Here it goes by itself, to see that the request does not come back.
        for reaction in [Reaction::Recorded, Reaction::NoClose] {
            let fault = with(reaction, open(RUN));
            assert_eq!(after(&[open(START), fault, RUN]), MainState::On);
        }
    }

    #[test]
    fn a_direction_makes_it_drive() {
        let mut vehicle = Vehicle::new();
        for direction in [Direction::Drive, Direction::Reverse] {
            vehicle.step(&RUN);
            assert_eq!(vehicle.state(direction), MainState::On);
        }
        vehicle.step(&START);
        for direction in [Direction::Drive, Direction::Reverse] {
            assert!(vehicle.is_ready());
            assert_eq!(vehicle.state(direction), MainState::Drive);
        }
        assert_eq!(vehicle.state(Direction::Neutral), MainState::Ready);
    }

    #[test]
    fn the_key_ends_every_state() {
        assert_eq!(after(&[RUN, KEY_OFF]), MainState::Off);
        assert_eq!(after(&[START, KEY_OFF]), MainState::Off);
        assert_eq!(after(&[START, KEY_OFF, RUN]), MainState::On);
        let fault = with(Reaction::ImmediateOpen, RUN);
        assert_eq!(
            after(&[
                fault,
                VehicleConditions {
                    key: false,
                    ..fault
                }
            ]),
            MainState::Off
        );
    }

    #[test]
    fn a_fault_that_opens_the_contactors_ends_ready_mode() {
        for reaction in [
            Reaction::NoClose,
            Reaction::ControlledOpen,
            Reaction::ImmediateOpen,
        ] {
            assert_eq!(after(&[START, with(reaction, RUN)]), MainState::Fault);
            assert_eq!(after(&[with(reaction, START)]), MainState::Fault);
        }
    }

    /// The car can be driven home with either kind of recorded fault, and only
    /// one of them refuses ready mode.
    #[test]
    fn a_recorded_fault_does_not_end_ready_mode() {
        for (reaction, ready) in [
            (Reaction::RecordedOnly, MainState::Ready),
            (Reaction::Recorded, MainState::On),
        ] {
            assert_eq!(after(&[START, with(reaction, RUN)]), MainState::Ready);
            assert_eq!(after(&[with(reaction, START)]), ready);
        }
    }

    #[test]
    fn a_shutdown_is_allowed_in_every_state_but_ready() {
        let allows = |steps: &[VehicleConditions]| {
            let mut vehicle = Vehicle::new();
            for conditions in steps {
                vehicle.step(conditions);
            }
            vehicle.allows_shutdown()
        };
        assert!(allows(&[]));
        assert!(allows(&[RUN]));
        assert!(allows(&[open(START)]));
        assert!(!allows(&[START]));
        assert!(allows(&[START, KEY_OFF]));
        assert!(allows(&[START, with(Reaction::ControlledOpen, RUN)]));
    }

    /// The contactors open before the vehicle state sees why.
    #[test]
    fn open_contactors_end_ready_mode() {
        assert_eq!(after(&[START, open(RUN), RUN]), MainState::On);
    }

    /// The steps of 10 ms until the power is released with the key off, at
    /// most 20 s.
    fn released_after(open: bool, discharged_at: Option<u32>) -> Option<u32> {
        let mut hold = PowerHold::On;
        (0..=20_000).step_by(10).find(|&now| {
            let discharged = discharged_at.is_some_and(|at| now >= at);
            hold.step(Instant::from_millis(now), false, open, discharged);
            !hold.is_on()
        })
    }

    #[test]
    fn the_power_is_held_until_the_link_is_discharged() {
        assert_eq!(released_after(true, Some(0)), Some(0));
        assert_eq!(released_after(true, Some(3_000)), Some(3_000));
    }

    #[test]
    fn the_power_is_held_at_most_10_s_after_the_contactors_opened() {
        assert_eq!(released_after(true, None), Some(10_000));
        assert_eq!(released_after(true, Some(15_000)), Some(10_000));
        assert_eq!(released_after(false, Some(0)), None);
    }

    #[test]
    fn released_power_comes_back_only_with_the_key() {
        let now = Instant::from_millis;
        let mut hold = PowerHold::On;
        hold.step(now(0), false, true, true);
        // The voltages are no longer known when the BMS controllers sleep.
        hold.step(now(10), false, true, false);
        assert_eq!(hold, PowerHold::Released);

        hold.step(now(20), true, true, false);
        assert!(hold.is_on());
        // The limit runs from the start again.
        hold.step(now(15_000), false, true, false);
        hold.step(now(24_990), false, true, false);
        assert!(hold.is_on());
        hold.step(now(25_000), false, true, false);
        assert!(!hold.is_on());
    }
}
