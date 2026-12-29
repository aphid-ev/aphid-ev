//! The snapshot the BMS application takes each step.

use crate::auxiliary::MainContacts;
use crate::current::RawCurrent;
use can2::{
    AliveCounter, Bms, CellVoltage, Celsius, ContactorCommand, Numbered, StringCharge,
    StringCurrent,
};
use ecu_core::{Instant, Millivolts};

/// How many milliseconds of current one step can take. Twice the period of
/// the step, so that a late step loses no charge.
pub const MAX_CURRENTS: usize = 20;
/// The cell boards of a pack, one on each module.
pub const BOARDS: usize = 6;
/// The cells that one board measures, which are in series.
pub const CELLS_PER_BOARD: usize = 8;
/// The temperature sensors that one board measures.
pub const SENSORS_PER_BOARD: usize = 2;

/// Everything the BMS application reads in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Inputs {
    /// The mean string current of each millisecond since the last step,
    /// oldest first. `None` for a millisecond without a valid measurement and after
    /// the newest one. The rear BMS has no shunt, so it has only `None`.
    pub currents: [Option<RawCurrent>; MAX_CURRENTS],
    /// What each cell board has sent since the last step. The board at the
    /// pack negative is first.
    pub boards: [BoardReading; BOARDS],
    pub voltages: PackVoltages,
    /// The auxiliary contacts, when [`Outputs::read_contacts`] asked for them
    /// in the last step. `None` without a valid reading.
    ///
    /// [`Outputs::read_contacts`]: crate::Outputs::read_contacts
    pub contacts: Option<MainContacts>,
    /// The supply of the contactor coils from the VCM is present.
    pub safe_power: bool,
    pub received: Received,
}

/// The voltages on the two sides of the main contactors. `None` for one that
/// is not known, so that it never passes for 0 V.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PackVoltages {
    /// Across the cell stack, inside the contactors.
    pub stack: Option<Millivolts>,
    /// Across the terminals of the pack, outside the contactors. 0 V when
    /// the terminals are reversed.
    pub output: Option<Millivolts>,
}

/// The voltages of the cells on one board, all from the same conversion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CellReading {
    /// When the board converted them, on the clock of the step. The values
    /// arrive up to 77 ms later, and the current may have changed since.
    pub converted: Instant,
    /// The cell at the negative end of the module is first.
    pub voltages: [CellVoltage; CELLS_PER_BOARD],
}

/// The newest values from one cell board. `None` when no reading has been
/// completed since the last step, or when any value in it is wrong or not
/// known, such as after a frame with a wrong CRC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BoardReading {
    pub cells: Option<CellReading>,
    pub temperatures: Option<[Celsius; SENSORS_PER_BOARD]>,
}

/// The newest valid message of each kind received since the last step,
/// already decoded. `None` when none arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Received {
    pub contactor_command: Option<Numbered<ContactorCommand>>,
    pub string_charge: Option<StringCharge>,
    /// The string current that the front BMS measured. The alive counter
    /// tells a new message from a repeated one.
    pub string_current: Option<Numbered<Option<StringCurrent>>>,
}

impl Received {
    /// Sorts a decoded CAN2 message into its slot. A newer message of the
    /// same kind replaces the older one. Messages the application does not
    /// use are dropped.
    pub fn receive_can2(&mut self, message: can2::Message, counter: AliveCounter) {
        match message {
            can2::Message::ContactorCommand(message) => {
                self.contactor_command = Some(Numbered { message, counter });
            }
            can2::Message::StringCharge(charge) => self.string_charge = Some(charge),
            can2::Message::BmsMeasurements(Bms::Front, measurements) => {
                self.string_current = Some(Numbered {
                    message: measurements.current,
                    counter,
                });
            }
            _ => {}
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
            let charge = StringCharge::from_milliampere_seconds(sum);
            received.receive_can2(can2::Message::StringCharge(charge), AliveCounter::default());
        }

        assert_eq!(
            received.string_charge,
            Some(StringCharge::from_milliampere_seconds(200))
        );
    }

    #[test]
    fn the_newest_contactor_command_wins_with_its_counter() {
        let close = ContactorCommand {
            fault_clear: true,
            ..ContactorCommand::default()
        };
        let mut received = Received::default();
        for (count, message) in [(3, close), (4, ContactorCommand::default())] {
            let message = can2::Message::ContactorCommand(message);
            received.receive_can2(message, AliveCounter::new(count));
        }

        assert_eq!(
            received.contactor_command,
            Some(Numbered {
                message: ContactorCommand::default(),
                counter: AliveCounter::new(4)
            })
        );
    }

    #[test]
    fn the_string_current_keeps_its_counter() {
        let mut received = Received::default();
        let current = StringCurrent::from_deciamperes(-120);
        let counter = AliveCounter::new(9);
        received.receive_can2(
            can2::Message::BmsMeasurements(
                Bms::Front,
                can2::BmsMeasurements {
                    current,
                    ..can2::BmsMeasurements::default()
                },
            ),
            counter,
        );

        assert_eq!(
            received.string_current,
            Some(Numbered {
                message: current,
                counter
            })
        );
    }

    #[test]
    fn other_messages_are_dropped() {
        let mut received = Received::default();
        for message in [
            can2::Message::BmsStatus(Bms::Rear, can2::BmsStatus::default()),
            // Only the front BMS has a shunt.
            can2::Message::BmsMeasurements(Bms::Rear, can2::BmsMeasurements::default()),
        ] {
            received.receive_can2(message, AliveCounter::default());
        }

        assert_eq!(received, Received::default());
    }
}
