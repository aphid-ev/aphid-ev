//! The snapshot the application takes each step.

use aphid_can::{AliveCounter, Message, Numbered, TripStatus, VehicleStatus};

/// The newest valid message of each kind received since the last step, or
/// `None` when none arrived, and what does not come from a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inputs {
    pub vehicle_status: Option<Numbered<VehicleStatus>>,
    pub trip_status: Option<Numbered<TripStatus>>,
    /// A valid message arrived from the VCM, or a request from the service
    /// tool.
    pub keep_awake: bool,
    /// The Beetle's own harness feeds the lead to the turn signal lamp of
    /// the original speedometer. It goes on and off with the signals.
    pub turn_signal: bool,
}

impl Inputs {
    /// Sorts a decoded message into its slot. A newer message of the same
    /// kind replaces the older one. Of the messages that the display does not
    /// show, only those from the VCM count, and only to keep it awake.
    pub fn receive(&mut self, message: Message, counter: AliveCounter) {
        self.keep_awake |= message.keeps_awake();
        match message {
            Message::VehicleStatus(message) => {
                self.vehicle_status = Some(Numbered { message, counter });
            }
            Message::TripStatus(message) => {
                self.trip_status = Some(Numbered { message, counter });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::{Bms, BmsStatus, ContactorCommand};
    use ecu_core::{Power, Speed};

    #[test]
    fn the_newest_message_of_each_kind_is_kept() {
        let status = |speed| VehicleStatus {
            speed: Speed::from_deci_kmh(speed),
            ..VehicleStatus::default()
        };
        let trip = TripStatus {
            power: Power::from_decawatts(-660),
            odometer: None,
        };
        let mut inputs = Inputs::default();
        inputs.receive(Message::VehicleStatus(status(100)), AliveCounter::new(1));
        inputs.receive(Message::TripStatus(trip), AliveCounter::new(7));
        inputs.receive(Message::VehicleStatus(status(200)), AliveCounter::new(2));

        assert_eq!(
            inputs,
            Inputs {
                vehicle_status: Some(Numbered {
                    message: status(200),
                    counter: AliveCounter::new(2),
                }),
                trip_status: Some(Numbered {
                    message: trip,
                    counter: AliveCounter::new(7),
                }),
                keep_awake: true,
                turn_signal: false,
            }
        );
    }

    #[test]
    fn another_message_from_the_vcm_only_keeps_the_display_awake() {
        let mut inputs = Inputs::default();
        inputs.receive(
            Message::ContactorCommand(ContactorCommand::default()),
            AliveCounter::new(0),
        );

        assert_eq!(
            inputs,
            Inputs {
                keep_awake: true,
                ..Inputs::default()
            }
        );
    }

    #[test]
    fn a_message_from_a_bms_does_not_keep_the_display_awake() {
        let mut inputs = Inputs::default();
        inputs.receive(
            Message::BmsStatus(Bms::Front, BmsStatus::default()),
            AliveCounter::new(0),
        );

        assert_eq!(inputs, Inputs::default());
    }
}
