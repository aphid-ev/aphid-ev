//! The snapshot the main application takes each step.

use can2::{AliveCounter, Bms, BmsMeasurements, BmsStatus, Numbered};
use ecu_core::{Distance, Millivolts};
use ev_can::InverterStatus;
use vcm_common::link::{Accelerator, MonitorToMain};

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

/// The level of each switch input at the MCU pin, true for high.
///
/// The 12 V inputs read high while their switch is closed. ACCEL HOME, LOCK FB
/// and CHG STOP are switches to ground with pull-ups, so they read low while
/// closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Switches {
    /// The key in RUN.
    pub ign: bool,
    /// The key in START.
    pub crank: bool,
    pub brake1: bool,
    pub brake2: bool,
    /// The gear lever's pair toward D; D2 is the normally closed switch.
    pub d1: bool,
    pub d2: bool,
    /// The gear lever's pair toward R; R2 is the normally closed switch.
    pub r1: bool,
    pub r2: bool,
    /// Low while the accelerator pedal is at its rest stop.
    pub pedal_home: bool,
    pub park_brake: bool,
    /// High while the HV interlock loop is closed.
    pub interlock: bool,
    pub lock_fb: bool,
    pub chg_stop: bool,
}

impl Switches {
    /// The brake is applied when either switch is closed, also while they
    /// disagree.
    pub const fn is_brake_applied(&self) -> bool {
        self.brake1 || self.brake2
    }

    /// The home switch of the accelerator pedal is closed.
    pub const fn is_pedal_home(&self) -> bool {
        !self.pedal_home
    }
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
    pub monitor: Option<MonitorToMain>,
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

    /// Sorts a decoded CAN2 message into its slot, as
    /// [`Received::receive_ev_can`] does.
    pub fn receive_can2(&mut self, message: can2::Message, counter: AliveCounter) {
        match message {
            can2::Message::BmsStatus(bms, message) => {
                self.bms_mut(bms).status = Some(Numbered { message, counter });
            }
            can2::Message::BmsMeasurements(bms, message) => {
                self.bms_mut(bms).measurements = Some(Numbered { message, counter });
            }
            _ => {}
        }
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
            current: -12,
            rpm: Some(1500),
            error: 0,
        }));

        assert_eq!(
            received.inverter_status,
            Some(InverterStatus {
                dc_link: Millivolts::new(350_000),
                current: -12,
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
                current: 0,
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

        received.receive_can2(
            can2::Message::ContactorCommand(can2::ContactorCommand::default()),
            AliveCounter::default(),
        );

        assert_eq!(received, Received::default());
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
        received.receive_can2(can2::Message::BmsStatus(Bms::Front, status), counter);
        received.receive_can2(
            can2::Message::BmsMeasurements(Bms::Rear, measurements),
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
