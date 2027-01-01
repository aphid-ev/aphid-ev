//! What the main application sets each step. The binary applies all of it
//! every time.

use crate::fault_log::NewFault;
use crate::service::Gateway;
pub use aphid_can::vcm::{InletLock, Pins};
use aphid_can::{ContactorCommand, Message, Numbered};
use ecu_core::{Distance, Duration, Speed};
use ev_can::TorqueRequest;
use parameters::{Answer, EcuState, Refusal, Request, SemVer};
use vcm_common::high_side::{Channel, Channels, Load};
use vcm_common::link::MainToSupervisor;

/// How often `0x50B` is sent, a published figure.
pub const SLOW_KEEPALIVE_PERIOD: Duration = Duration::from_millis(100);

/// Every output of the main MCU. `Default` has every pin off, zero torque
/// and every contactor open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    pub pins: Pins,
    pub ev_can: EvCanFrames,
    /// Sent to both BMS controllers on Aphid-CAN.
    pub contactors: ContactorCommand,
    /// Whether every contactor is commanded open and has had the time to open.
    pub contactors_open: bool,
    pub supervisor: MainToSupervisor,
    /// The output of high-side chip 1 to show on its sense pin until the
    /// next step.
    pub high_side_select: Channel,
    /// What the outputs of high-side chip 1 carry, in the order of
    /// the conversion from [`Pins`]. For the service tool. An overload has no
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
    /// Sent on Aphid-CAN for the display and the manager, in the steps that have
    /// one. There is at most one, so that the contactor command of the next step
    /// does not wait.
    pub status: Option<Numbered<Message>>,
    /// The MCU may reset into its bootloader, with the contactors open and the
    /// EV relay off. The binary resets after it has applied everything else.
    pub reset: bool,
    /// Which received frames go out on the other bus until the next step. No
    /// other frame may.
    pub gateway: Gateway,
    /// The version that the supervisor reports. `None` while none of its messages
    /// counts, so also with another link version and during its update.
    pub supervisor_firmware: Option<SemVer>,
}

impl Outputs {
    /// Answers a request to the supervisor, which is not on Aphid-CAN. Only its version is
    /// known here, and the supervisor has no parameters. `None` while the supervisor
    /// is not there, as from any node that is missing.
    pub fn answer_for_supervisor(&self, request: Request) -> Option<Answer> {
        let firmware = self.supervisor_firmware?;
        Some(match request {
            Request::FirmwareVersion => Answer::FirmwareVersion(firmware),
            _ => Answer::refuse(request, Refusal::UnknownCommand),
        })
    }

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
