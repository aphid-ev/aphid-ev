//! What the main application sets each step. The binary applies all of it
//! every time.

use can2::ContactorCommand;
use ecu_core::MillinewtonMetres;
use vcm_common::link::MainToMonitor;

/// Every output of the main MCU. `Default` has every pin off, zero torque
/// and every contactor open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    pub pins: Pins,
    pub ev_can: EvCanFrames,
    /// Sent to both BMS controllers on CAN2.
    pub contactors: ContactorCommand,
    pub monitor: MainToMonitor,
}

/// The level of each output pin, true for on. The inlet lock's two pins
/// are set through [`InletLock`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Pins {
    /// Holds the buck converter on after the key or the cable is gone.
    pub keep_alive: bool,
    pub stop: bool,
    pub reverse: bool,
    pub dcdc_en: bool,
    pub ev_ctrl: bool,
    pub fan_ctrl: bool,
    pub inlet_lock: InletLock,
    pub led_red: bool,
    pub led_grn: bool,
}

/// The drive of the inlet lock motor. The motor sits across LOCK A and
/// LOCK B of an H-bridge, which reverses the polarity to lock and unlock.
/// Both pins on at once is not a drive, so the pins have no field each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum InletLock {
    /// Both pins off.
    #[default]
    Off,
    /// LOCK A on, LOCK B off.
    Lock,
    /// LOCK B on, LOCK A off.
    Unlock,
}

impl InletLock {
    /// The levels of LOCK A and LOCK B.
    pub const fn pins(self) -> (bool, bool) {
        match self {
            Self::Off => (false, false),
            Self::Lock => (true, false),
            Self::Unlock => (false, true),
        }
    }
}

/// The frames to send on EV-CAN this step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EvCanFrames {
    pub torque_request: TorqueRequest,
}

/// The torque request to the inverter, sent every step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TorqueRequest {
    /// Positive is forward.
    pub torque: MillinewtonMetres,
    /// Loops 0 to 3, one step per frame.
    pub counter: u8,
}

impl EvCanFrames {
    /// The frames as EV-CAN messages, ready to encode.
    pub fn messages(&self) -> [ev_can::Message; 1] {
        [ev_can::Message::TorqueRequest {
            torque: self.torque_request.torque,
            counter: self.torque_request.counter,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_off_with_zero_torque() {
        let outputs = Outputs::default();

        assert_eq!(outputs.pins, Pins::default());
        assert!(!outputs.pins.keep_alive && !outputs.pins.ev_ctrl && !outputs.pins.dcdc_en);
        assert_eq!(
            outputs.ev_can.torque_request.torque,
            MillinewtonMetres::ZERO
        );
        let ContactorCommand {
            front,
            rear,
            fault_clear,
            balance_to,
        } = outputs.contactors;
        assert!(!front.negative && !front.positive && !front.precharge);
        assert!(!rear.negative && !rear.positive);
        assert!(!fault_clear);
        assert_eq!(balance_to, None);
    }

    #[test]
    fn the_inlet_lock_drives_at_most_one_pin() {
        assert_eq!(InletLock::default().pins(), (false, false));
        assert_eq!(InletLock::Lock.pins(), (true, false));
        assert_eq!(InletLock::Unlock.pins(), (false, true));
    }

    #[test]
    fn the_torque_request_becomes_an_ev_can_message() {
        let frames = EvCanFrames {
            torque_request: TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(-40),
                counter: 2,
            },
        };

        assert_eq!(
            frames.messages(),
            [ev_can::Message::TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(-40),
                counter: 2
            }]
        );
    }
}
