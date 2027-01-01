//! The snapshot the BMS application takes each step.

use crate::auxiliary::MainContacts;
use crate::current::RawCurrent;
use crate::state_of_charge::ChargeEstimate;
use crate::voltages::LeadState;
use aphid_can::{AliveCounter, Bms, CellVoltage, Celsius, ContactorCommand, Numbered};
use boot_protocol::Frame as BootFrame;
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

/// One value for each cell, by the board that measures it. The board at the
/// pack negative is first, and so is its cell at that end.
pub type PerCell<T> = [[T; CELLS_PER_BOARD]; BOARDS];

/// What the FRAM held when the BMS started, from
/// [`RecordStore::load`](parameters::RecordStore::load). `None` for a
/// value that is not known.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Stored {
    pub output_lead: Option<LeadState>,
    pub charge: Option<ChargeEstimate>,
}

/// Everything the BMS application reads in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Inputs {
    /// The mean string current of each millisecond since the last step,
    /// oldest first. `None` for a millisecond without a valid measurement and after
    /// the newest one.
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
    /// The programming device has asked this BMS to reset into its
    /// bootloader.
    pub reset_requested: bool,
}

impl Received {
    /// Sorts a decoded Aphid-CAN message into its slot. A newer message of the
    /// same kind replaces the older one. Messages the application does not
    /// use are dropped.
    pub fn receive_aphid_can(&mut self, message: aphid_can::Message, counter: AliveCounter) {
        if let aphid_can::Message::ContactorCommand(message) = message {
            self.contactor_command = Some(Numbered { message, counter });
        }
    }

    /// Takes a frame of the bootloader's protocol from Aphid-CAN. Only a
    /// **Reset request** for the node of `bms`, which is this one, counts.
    pub fn receive_boot(&mut self, bms: Bms, frame: &BootFrame) {
        self.reset_requested |= frame.as_reset_request() == Some(bms.node());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boot_protocol::NodeId;

    #[test]
    fn the_newest_contactor_command_wins_with_its_counter() {
        let close = ContactorCommand {
            fault_clear: true,
            ..ContactorCommand::default()
        };
        let mut received = Received::default();
        for (count, message) in [(3, close), (4, ContactorCommand::default())] {
            let message = aphid_can::Message::ContactorCommand(message);
            received.receive_aphid_can(message, AliveCounter::new(count));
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
    fn other_messages_are_dropped() {
        let mut received = Received::default();
        for message in [
            aphid_can::Message::BmsStatus(Bms::Rear, aphid_can::BmsStatus::default()),
            // Each BMS uses only what it measures itself.
            aphid_can::Message::BmsMeasurements(Bms::Front, aphid_can::BmsMeasurements::default()),
        ] {
            received.receive_aphid_can(message, AliveCounter::default());
        }

        assert_eq!(received, Received::default());
    }

    #[test]
    fn only_a_reset_request_for_this_pack_counts() {
        for (bms, own) in [
            (Bms::Front, NodeId::FRONT_BMS),
            (Bms::Rear, NodeId::REAR_BMS),
        ] {
            let mut received = Received::default();
            for node in (0..16).filter_map(NodeId::new) {
                received.receive_boot(bms, &BootFrame::catch(node));
                if node != own {
                    received.receive_boot(bms, &BootFrame::reset_request(node));
                }
            }
            assert_eq!(received, Received::default());

            received.receive_boot(bms, &BootFrame::reset_request(own));
            assert!(received.reset_requested);
            // A later frame in the same step does not take it back.
            received.receive_boot(bms, &BootFrame::catch(own));
            assert!(received.reset_requested);
        }
    }
}
