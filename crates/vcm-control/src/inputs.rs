//! The snapshot the main application takes each step.

use crate::bms::BmsFastStatus;
use ecu_core::Millivolts;
use vcm_common::link::MonitorToMain;

/// Everything the main application reads in one step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Inputs {
    pub switches: Switches,
    pub analog: Analog,
    pub received: Received,
}

/// The level of each switch input at the MCU pin, true for high.
///
/// The 12 V inputs read high while their switch is closed. LOCK FB and
/// CHG STOP are switches to ground with pull-ups, so they read low while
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
    /// The gear lever's forward pair; D2 is the normally closed switch.
    pub d1: bool,
    pub d2: bool,
    /// The gear lever's reverse pair; R2 is the normally closed switch.
    pub r1: bool,
    pub r2: bool,
    pub park_brake: bool,
    /// High while the HV interlock loop is closed.
    pub interlock: bool,
    pub lock_fb: bool,
    pub chg_stop: bool,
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
}

/// The newest valid message of each kind received since the last step,
/// already decoded. `None` when none arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Received {
    pub inverter_status: Option<InverterStatus>,
    pub front_bms: Option<BmsFastStatus>,
    pub rear_bms: Option<BmsFastStatus>,
    pub monitor: Option<MonitorToMain>,
}

/// The inverter's status on EV-CAN. Only `dc_link` is verified; see the
/// `ev-can` crate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InverterStatus {
    pub dc_link: Millivolts,
    pub current: i16,
    pub rpm: i16,
    pub error: u8,
}

impl Received {
    /// Sorts a decoded EV-CAN message into its slot. A newer message of the
    /// same kind replaces the older one. Messages the application does not
    /// use are dropped.
    pub fn receive_ev_can(&mut self, message: ev_can::Message) {
        if let ev_can::Message::InverterStatus {
            millivolt,
            current,
            rpm,
            error,
        } = message
        {
            self.inverter_status = Some(InverterStatus {
                dc_link: Millivolts::new(millivolt),
                current,
                rpm,
                error,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inverter_status_lands_in_its_slot() {
        let mut received = Received::default();
        received.receive_ev_can(ev_can::Message::InverterStatus {
            millivolt: 350_000,
            current: -12,
            rpm: 1500,
            error: 0,
        });

        assert_eq!(
            received.inverter_status,
            Some(InverterStatus {
                dc_link: Millivolts::new(350_000),
                current: -12,
                rpm: 1500,
                error: 0,
            })
        );
    }

    #[test]
    fn the_newest_inverter_status_wins() {
        let mut received = Received::default();
        for millivolt in [100_000, 200_000] {
            received.receive_ev_can(ev_can::Message::InverterStatus {
                millivolt,
                current: 0,
                rpm: 0,
                error: 0,
            });
        }

        assert_eq!(
            received.inverter_status.map(|status| status.dc_link),
            Some(Millivolts::new(200_000))
        );
    }

    #[test]
    fn other_messages_are_dropped() {
        let mut received = Received::default();
        received.receive_ev_can(ev_can::Message::TorqueRequest {
            torque: 10,
            counter: 1,
        });
        received.receive_ev_can(ev_can::Message::InverterTemperature {
            motor_temperature: 40,
            inverter_temperature: 35,
        });

        assert_eq!(received, Received::default());
    }
}
