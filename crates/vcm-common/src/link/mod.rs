//! The serial link between the VCM's main and monitor MCUs.
//!
//! Each MCU sends its whole state every [`SEND_PERIOD`], as a postcard
//! message framed with COBS and protected by a CRC. There are no requests
//! and no replies. Every message carries a sequence number and echoes the
//! last sequence number received, so each side can tell that the other
//! still sends and still receives. [`Link`] is one MCU's end of it.
//!
//! The two MCUs are flashed separately, so this is a wire format: a change
//! to a message changes [`PROTOCOL_VERSION`] and means flashing both.

mod end;
mod frame;
mod sequence;
mod tracker;

pub use end::Link;
pub use frame::{
    Decoder, EncodeError, FrameError, MainToMonitorDecoder, Message, MonitorToMainDecoder,
};
pub use sequence::Sequence;

use aphid_can::Direction;
pub use aphid_can::vcm::MainState;
use aphid_can::vcm::MonitorMode;
use boot_protocol::SemVer;
use ecu_core::{Duration, Millivolts};
use postcard::experimental::max_size::MaxSize;
use serde::{Deserialize, Serialize};

/// The version of the messages below. Each frame starts with it, and a
/// frame with another version is dropped.
pub const PROTOCOL_VERSION: u8 = 1;

/// How often each MCU sends its message: every step.
pub const SEND_PERIOD: Duration = Duration::from_millis(10);

/// The bit rate of the UART between the two MCUs, 8 data bits, no parity and
/// one stop bit. The longest frame takes about 3 ms of a [`SEND_PERIOD`].
pub const BAUD_RATE: u32 = 115_200;

/// How long the other MCU may go without a message that counts before it
/// is lost; see [`Link`].
pub const LINK_TIMEOUT: Duration = Duration::from_millis(100);

/// How long the main application has to bring its torque request down after
/// the monitor has asked for a stop. The answer takes about 30 ms.
pub const STOP_TORQUE_TIMEOUT: Duration = Duration::from_millis(100);
/// How long the main application has to release safe power after the monitor
/// has asked for a stop. It waits at most 1 s for the current to fall.
pub const STOP_TIMEOUT: Duration = Duration::from_millis(1_500);

/// The sequence numbers and the echo every message starts with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Header {
    /// One more than in the sender's previous message.
    pub sequence: Sequence,
    /// The sequence number of the last message the sender accepted from the
    /// other MCU. `None` until it has accepted one.
    pub echo: Option<Sequence>,
}

/// The accelerator as one MCU measures it, at its ADC pins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Accelerator {
    pub signal1: Millivolts,
    pub signal2: Millivolts,
    pub supply: Millivolts,
}

/// A fault that the monitor has found, from the `monitor-firmware` wiki
/// page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MonitorFault {
    InterlockOpen,
    MainLost,
    /// The torque requests on EV-CAN are missing or do not advance.
    TorqueRequestLost,
    AcceleratorSignal,
    AcceleratorSupply,
    /// The requested torque is above a limit.
    TorqueRequest,
    DirectionChange,
    /// The main application did not stop when the monitor asked for it.
    StopIgnored,
}

impl MonitorFault {
    /// Whether the monitor asks the main application to stop the car before
    /// it cuts safe power, so that the contactors open without load. For the
    /// other faults it cuts at once: the loop protects people, and a main
    /// application that is lost can neither be told nor be watched.
    pub const fn allows_stop(self) -> bool {
        match self {
            Self::AcceleratorSignal
            | Self::AcceleratorSupply
            | Self::TorqueRequest
            | Self::DirectionChange => true,
            Self::InterlockOpen | Self::MainLost | Self::TorqueRequestLost | Self::StopIgnored => {
                false
            }
        }
    }

    /// Whether the fault shows that the main application no longer does what
    /// it should. The monitor then takes the main MCU off EV-CAN as well as
    /// cutting safe power. A main application that has stopped when it was
    /// asked to stays on the bus.
    pub const fn blames_main(self) -> bool {
        match self {
            Self::MainLost | Self::TorqueRequestLost | Self::StopIgnored => true,
            Self::InterlockOpen
            | Self::AcceleratorSignal
            | Self::AcceleratorSupply
            | Self::TorqueRequest
            | Self::DirectionChange => false,
        }
    }
}

/// The fault as the VCM reports it on Aphid-CAN.
impl From<MonitorFault> for aphid_can::Fault {
    fn from(fault: MonitorFault) -> Self {
        match fault {
            MonitorFault::InterlockOpen => Self::MonitorInterlockOpen,
            MonitorFault::MainLost => Self::MonitorMainLost,
            MonitorFault::TorqueRequestLost => Self::MonitorTorqueRequestLost,
            MonitorFault::AcceleratorSignal => Self::MonitorAcceleratorSignal,
            MonitorFault::AcceleratorSupply => Self::MonitorAcceleratorSupply,
            MonitorFault::TorqueRequest => Self::MonitorTorqueRequest,
            MonitorFault::DirectionChange => Self::MonitorDirectionChange,
            MonitorFault::StopIgnored => Self::MonitorStopIgnored,
        }
    }
}

/// The monitor's state, from the `monitor-firmware` wiki page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MonitorState {
    #[default]
    Init,
    Active,
    /// Safe power is still on, and the main application has to open the
    /// contactors because of this fault.
    Stopping(MonitorFault),
    Fault(MonitorFault),
}

impl MonitorState {
    /// The fault that the monitor has found, whether it still waits for a stop
    /// or has cut safe power.
    pub const fn fault(self) -> Option<MonitorFault> {
        match self {
            Self::Stopping(fault) | Self::Fault(fault) => Some(fault),
            Self::Init | Self::Active => None,
        }
    }
}

/// The state as the VCM sends it in its live data, without the fault.
impl From<MonitorState> for MonitorMode {
    fn from(state: MonitorState) -> Self {
        match state {
            MonitorState::Init => Self::Init,
            MonitorState::Active => Self::Active,
            MonitorState::Stopping(_) => Self::Stopping,
            MonitorState::Fault(_) => Self::Fault,
        }
    }
}

/// What the main MCU sends to the monitor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MainToMonitor {
    pub header: Header,
    pub state: MainState,
    /// The direction the main application has selected.
    pub direction: Direction,
    /// The main application asks the monitor to switch safe power on.
    pub safe_power_request: bool,
    pub accelerator: Accelerator,
}

/// What the monitor sends to the main MCU.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MonitorToMain {
    pub header: Header,
    pub state: MonitorState,
    /// The monitor drives safe power on.
    pub safe_power: bool,
    /// The level of the interlock input at the monitor, true when closed.
    pub interlock: bool,
    pub accelerator: Accelerator,
    /// The version of the monitor's firmware, for the service tool. The monitor
    /// is not on Aphid-CAN, so the main application answers for it.
    pub firmware: SemVer,
}
