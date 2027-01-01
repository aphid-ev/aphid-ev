//! The snapshot the main application takes each step.

pub use aphid_can::vcm::Switches;
use aphid_can::{AliveCounter, Bms, BmsMeasurements, BmsStatus, Numbered};
use boot_protocol::{Frame as BootFrame, NodeId};
use ecu_core::{Distance, Millivolts};
use ev_can::InverterStatus;
use vcm_common::link::{Accelerator, SupervisorToMain};

use crate::service::ServiceFrames;

/// Everything the main application reads in one step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Inputs {
    pub switches: Switches,
    pub analog: Analog,
    pub received: Received,
    /// The odometer reading that the service tool has written since the last
    /// step, which [`Settings::answer`](crate::Settings::answer) sets.
    pub new_odometer: Option<Distance>,
}

/// The voltage at each ADC pin, in millivolts. The dividers in front of the
/// pins are scaled in `vcm-common`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Analog {
    pub accel1: Millivolts,
    pub accel2: Millivolts,
    pub accel_supply: Millivolts,
    pub b_plus: Millivolts,
    pub safe_power: Millivolts,
    pub pp: Millivolts,
    /// The sense pin of high-side chip 1, sampled with the select pins as the
    /// last step returned them.
    pub high_side_sense: Millivolts,
}

impl Analog {
    /// The accelerator at the ADC pins.
    pub const fn accelerator(&self) -> Accelerator {
        Accelerator {
            signal1: self.accel1,
            signal2: self.accel2,
            supply: self.accel_supply,
        }
    }
}

/// The newest valid message of each kind received since the last step,
/// already decoded. `None` when none arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Received {
    pub inverter_status: Option<InverterStatus>,
    pub front_bms: ReceivedBms,
    pub rear_bms: ReceivedBms,
    pub supervisor: Option<SupervisorToMain>,
    /// The programming device has asked the main MCU to reset into its
    /// bootloader.
    pub reset_requested: bool,
    /// What a service tool has sent. The binary passes the identifier of every
    /// frame from Aphid-CAN to [`ServiceFrames::receive_aphid_can`].
    pub service: ServiceFrames,
}

/// The newest valid messages from one BMS since the last step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ReceivedBms {
    pub status: Option<Numbered<BmsStatus>>,
    pub measurements: Option<Numbered<BmsMeasurements>>,
}

impl Received {
    /// Sorts a decoded EV-CAN message into its slot. A newer message of the
    /// same kind replaces the older one. Messages the application does not
    /// use are dropped.
    pub fn receive_ev_can(&mut self, message: ev_can::Message) {
        if let ev_can::Message::InverterStatus(status) = message {
            self.inverter_status = Some(status);
        }
    }

    /// Sorts a decoded Aphid-CAN message into its slot, as
    /// [`Received::receive_ev_can`] does.
    pub fn receive_aphid_can(&mut self, message: aphid_can::Message, counter: AliveCounter) {
        match message {
            aphid_can::Message::BmsStatus(bms, message) => {
                self.bms_mut(bms).status = Some(Numbered { message, counter });
            }
            aphid_can::Message::BmsMeasurements(bms, message) => {
                self.bms_mut(bms).measurements = Some(Numbered { message, counter });
            }
            _ => {}
        }
    }

    /// Takes a frame of the bootloader's protocol from Aphid-CAN. Only a **Reset
    /// request** for the main MCU counts.
    pub fn receive_boot(&mut self, frame: &BootFrame) {
        self.reset_requested |= frame.as_reset_request() == Some(NodeId::VCM);
    }

    fn bms_mut(&mut self, bms: Bms) -> &mut ReceivedBms {
        match bms {
            Bms::Front => &mut self.front_bms,
            Bms::Rear => &mut self.rear_bms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::MillinewtonMetres;

    #[test]
    fn the_inverter_status_lands_in_its_slot() {
        let mut received = Received::default();
        received.receive_ev_can(ev_can::Message::InverterStatus(InverterStatus {
            dc_link: Millivolts::new(350_000),
            torque: MillinewtonMetres::from_newton_metres(-12),
            rpm: Some(1500),
            error: 0,
        }));

        assert_eq!(
            received.inverter_status,
            Some(InverterStatus {
                dc_link: Millivolts::new(350_000),
                torque: MillinewtonMetres::from_newton_metres(-12),
                rpm: Some(1500),
                error: 0,
            })
        );
    }

    #[test]
    fn the_newest_inverter_status_wins() {
        let mut received = Received::default();
        for millivolt in [100_000, 200_000] {
            received.receive_ev_can(ev_can::Message::InverterStatus(InverterStatus {
                dc_link: Millivolts::new(millivolt),
                torque: MillinewtonMetres::ZERO,
                rpm: Some(0),
                error: 0,
            }));
        }

        assert_eq!(
            received.inverter_status.map(|status| status.dc_link),
            Some(Millivolts::new(200_000))
        );
    }

    #[test]
    fn other_messages_are_dropped() {
        let mut received = Received::default();
        received.receive_ev_can(ev_can::Message::TorqueRequest(ev_can::TorqueRequest {
            torque: MillinewtonMetres::from_newton_metres(10),
            counter: 1,
        }));
        received.receive_ev_can(ev_can::Message::InverterTemperature {
            motor_temperature: 40,
            inverter_temperature: 35,
        });

        received.receive_aphid_can(
            aphid_can::Message::ContactorCommand(aphid_can::ContactorCommand::default()),
            AliveCounter::default(),
        );

        assert_eq!(received, Received::default());
    }

    #[test]
    fn only_a_reset_request_for_the_main_mcu_counts() {
        let mut received = Received::default();
        for node in (1..16).filter_map(NodeId::new) {
            received.receive_boot(&BootFrame::reset_request(node));
        }
        received.receive_boot(&BootFrame::catch(NodeId::VCM));
        assert_eq!(received, Received::default());

        received.receive_boot(&BootFrame::reset_request(NodeId::VCM));
        assert!(received.reset_requested);
        // A frame after it does not take it back.
        received.receive_boot(&BootFrame::catch(NodeId::VCM));
        assert!(received.reset_requested);
    }

    #[test]
    fn each_bms_message_lands_in_the_slot_of_its_bms() {
        let status = BmsStatus {
            safe_power: true,
            ..BmsStatus::default()
        };
        let measurements = BmsMeasurements {
            stack: Some(Millivolts::new(177_600).into()),
            ..BmsMeasurements::default()
        };
        let mut received = Received::default();
        let counter = AliveCounter::new(3);
        received.receive_aphid_can(aphid_can::Message::BmsStatus(Bms::Front, status), counter);
        received.receive_aphid_can(
            aphid_can::Message::BmsMeasurements(Bms::Rear, measurements),
            counter,
        );

        assert_eq!(
            received,
            Received {
                front_bms: ReceivedBms {
                    status: Some(Numbered {
                        message: status,
                        counter,
                    }),
                    measurements: None,
                },
                rear_bms: ReceivedBms {
                    status: None,
                    measurements: Some(Numbered {
                        message: measurements,
                        counter,
                    }),
                },
                ..Received::default()
            }
        );
    }
}
