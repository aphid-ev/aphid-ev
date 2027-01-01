//! The shutdown before a reset into the bootloader, from the `bootloader` wiki
//! page under "Resetting the application".
//!
//! Safety-relevant: a reset releases every output at once. The contactors are
//! therefore open, and the EV relay is off, before the binary may reset.

/// How far the shutdown has come. It starts with a request that the
/// [`Vehicle`](crate::vehicle::Vehicle) allows, and nothing but the reset ends
/// it.
///
/// While it runs, the application acts as with the key off. The contactors then
/// open and the EV relay goes off as after any drive, and START and the gear
/// lever do nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shutdown {
    /// No request has been accepted.
    Idle,
    /// The contactors open and the DC link discharges, with the EV relay on.
    Running,
    /// The EV relay has been switched off.
    PoweredOff,
}

impl Shutdown {
    /// Accepts a request. One that is repeated changes nothing.
    pub fn start(&mut self) {
        if *self == Self::Idle {
            *self = Self::Running;
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::Idle
    }

    /// Runs one step. `powered` is true while the EV relay is on. Returns
    /// whether the MCU may reset, which is at the earliest one step after the
    /// relay went off.
    pub fn step(&mut self, powered: bool) -> bool {
        match self {
            Self::Idle => false,
            Self::Running => {
                if !powered {
                    *self = Self::PoweredOff;
                }
                false
            }
            Self::PoweredOff => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_resets_one_step_after_the_relay_goes_off() {
        let mut shutdown = Shutdown::Idle;
        shutdown.start();
        assert!(!shutdown.step(true));
        assert!(!shutdown.step(false));
        assert!(shutdown.step(false));
    }

    #[test]
    fn a_repeated_request_does_not_start_it_again() {
        let mut shutdown = Shutdown::Idle;
        shutdown.start();
        shutdown.step(false);
        shutdown.start();
        assert!(shutdown.step(false));
    }

    #[test]
    fn without_a_request_it_never_resets() {
        let mut shutdown = Shutdown::Idle;
        assert!(!shutdown.step(false));
        assert!(!shutdown.step(false));
        assert!(!shutdown.is_active());
    }
}
