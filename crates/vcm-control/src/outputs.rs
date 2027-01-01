//! What the main application sets each step. The binary applies all of it
//! every time.

use crate::fault_log::NewFault;
use can2::{ContactorCommand, FaultStatus};
use ecu_core::{Distance, Duration, Speed};
use ev_can::TorqueRequest;
use parameters::EcuState;
use vcm_common::high_side::{Channel, Channels, Load};
use vcm_common::link::MainToMonitor;

/// How often `0x50B` is sent, a published figure.
pub const SLOW_KEEPALIVE_PERIOD: Duration = Duration::from_millis(100);

/// Every output of the main MCU. `Default` has every pin off, zero torque
/// and every contactor open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    pub pins: Pins,
    pub ev_can: EvCanFrames,
    /// Sent to both BMS controllers on CAN2.
    pub contactors: ContactorCommand,
    /// Whether every contactor is commanded open and has had the time to open.
    pub contactors_open: bool,
    pub monitor: MainToMonitor,
    /// The output of high-side chip 1 to show on its sense pin until the
    /// next step.
    pub high_side_select: Channel,
    /// What the outputs of high-side chip 1 carry, in the order of
    /// [`Pins::high_side`]. For the service tool. An overload has no
    /// reaction, because the chip protects itself.
    pub high_side_loads: Channels<Load>,
    /// The speed of the car, without a direction. `None` while the inverter
    /// gives no valid motor speed.
    pub speed: Option<Speed>,
    /// For [`Settings::store`](crate::Settings::store). `None` while it is not
    /// known.
    pub odometer: Option<Distance>,
    /// A fault for the log, see [`Settings::store`](crate::Settings::store).
    /// When several latch at once, each step has the next one.
    pub new_fault: Option<NewFault>,
    /// Sent on CAN2 for the display and the manager, in the steps that have
    /// one.
    pub fault_status: Option<FaultStatus>,
}

impl Outputs {
    /// Whether the car stands still. Not while its speed is not known.
    pub fn is_standing(&self) -> bool {
        self.speed == Some(Speed::ZERO)
    }

    /// Whether the parameters that need open contactors can be written, see
    /// [`Settings`](crate::Settings).
    pub const fn ecu_state(&self) -> EcuState {
        if self.contactors_open {
            EcuState::Safe
        } else {
            EcuState::NotSafe
        }
    }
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

impl Pins {
    /// Which outputs of high-side chip 1 are switched on: the stop lamps,
    /// the reverse lamp, the EV relay and the fan relay.
    pub const fn high_side(&self) -> Channels<bool> {
        Channels {
            out0: self.stop,
            out1: self.reverse,
            out2: self.ev_ctrl,
            out3: self.fan_ctrl,
        }
    }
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

/// The frames to send on EV-CAN this step. The inverter needs all three kinds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EvCanFrames {
    pub torque_request: TorqueRequest,
    /// The counter of the keep-alive that goes out every step.
    pub keepalive_counter: u8,
    /// Whether the slow keep-alive goes out too, every
    /// [`SLOW_KEEPALIVE_PERIOD`].
    pub slow_keepalive: bool,
}

impl EvCanFrames {
    /// The frames as EV-CAN messages, ready to encode.
    pub fn messages(&self) -> impl Iterator<Item = ev_can::Message> {
        let every_step = [
            ev_can::Message::TorqueRequest(self.torque_request),
            ev_can::Message::VcmKeepalive1 {
                counter: self.keepalive_counter,
            },
        ];
        every_step.into_iter().chain(
            self.slow_keepalive
                .then_some(ev_can::Message::VcmKeepalive2),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::MillinewtonMetres;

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
    fn the_frames_become_ev_can_messages() {
        let mut frames = EvCanFrames {
            torque_request: TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(-40),
                counter: 2,
            },
            keepalive_counter: 6,
            slow_keepalive: false,
        };
        let every_step = [
            ev_can::Message::TorqueRequest(frames.torque_request),
            ev_can::Message::VcmKeepalive1 { counter: 6 },
        ];
        assert!(frames.messages().eq(every_step));

        frames.slow_keepalive = true;
        let slow = [ev_can::Message::VcmKeepalive2];
        assert!(frames.messages().eq(every_step.into_iter().chain(slow)));
    }
}
