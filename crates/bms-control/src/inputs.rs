//! The snapshot the BMS application takes each step.

use can2::{Contactors, StringCharge};
use ecu_core::Milliamperes;

/// How many milliseconds of current one step can take. Twice the period of
/// the step, so that a late step loses no charge.
pub const MAX_CURRENTS: usize = 20;

/// Everything the BMS application reads in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Inputs {
    /// The mean string current of each millisecond since the last step,
    /// oldest first and positive out of the battery. The offset is still in
    /// it. `None` for a millisecond without a valid measurement and after
    /// the newest one. The rear BMS has no shunt, so it has only `None`.
    pub currents: [Option<Milliamperes>; MAX_CURRENTS],
    /// The contactor outputs of this BMS as the pins drive them now.
    pub contactors: Contactors,
    pub received: Received,
}

/// The newest valid message of each kind received since the last step,
/// already decoded. `None` when none arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Received {
    pub string_charge: Option<StringCharge>,
}

impl Received {
    /// Sorts a decoded CAN2 message into its slot. A newer message of the
    /// same kind replaces the older one. Messages the application does not
    /// use are dropped.
    pub fn receive_can2(&mut self, message: can2::Message) {
        if let can2::Message::StringCharge(charge) = message {
            self.string_charge = Some(charge);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_string_charge_wins() {
        let mut received = Received::default();
        for sum in [100, 200] {
            received.receive_can2(can2::Message::StringCharge(
                StringCharge::from_milliampere_seconds(sum),
            ));
        }

        assert_eq!(
            received.string_charge,
            Some(StringCharge::from_milliampere_seconds(200))
        );
    }

    #[test]
    fn other_messages_are_dropped() {
        let mut received = Received::default();
        received.receive_can2(can2::Message::ContactorCommand(
            can2::ContactorCommand::default(),
        ));

        assert_eq!(received, Received::default());
    }
}
