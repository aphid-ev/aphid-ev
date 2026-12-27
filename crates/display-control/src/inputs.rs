//! The snapshot the application takes each step.

use can2::{AliveCounter, EnergyStatus, Message, Numbered, VehicleStatus};

/// The newest valid message of each kind received since the last step.
/// `None` when none arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inputs {
    pub vehicle_status: Option<Numbered<VehicleStatus>>,
    pub energy_status: Option<Numbered<EnergyStatus>>,
}

impl Inputs {
    /// Sorts a decoded message into its slot. A newer message of the same
    /// kind replaces the older one. Messages the display does not use are
    /// dropped.
    pub fn receive(&mut self, message: Message, counter: AliveCounter) {
        match message {
            Message::VehicleStatus(message) => {
                self.vehicle_status = Some(Numbered { message, counter });
            }
            Message::EnergyStatus(message) => {
                self.energy_status = Some(Numbered { message, counter });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use can2::{ContactorCommand, Power, Speed};

    #[test]
    fn the_newest_message_of_each_kind_is_kept() {
        let status = |speed| VehicleStatus {
            speed: Speed::from_deci_kmh(speed),
            ..VehicleStatus::default()
        };
        let energy = EnergyStatus {
            power: Power::from_decawatts(-660),
        };
        let mut inputs = Inputs::default();
        inputs.receive(Message::VehicleStatus(status(100)), AliveCounter::new(1));
        inputs.receive(Message::EnergyStatus(energy), AliveCounter::new(7));
        inputs.receive(Message::VehicleStatus(status(200)), AliveCounter::new(2));

        assert_eq!(
            inputs,
            Inputs {
                vehicle_status: Some(Numbered {
                    message: status(200),
                    counter: AliveCounter::new(2),
                }),
                energy_status: Some(Numbered {
                    message: energy,
                    counter: AliveCounter::new(7),
                }),
            }
        );
    }

    #[test]
    fn other_messages_are_dropped() {
        let mut inputs = Inputs::default();
        inputs.receive(
            Message::ContactorCommand(ContactorCommand::default()),
            AliveCounter::new(0),
        );

        assert_eq!(inputs, Inputs::default());
    }
}
