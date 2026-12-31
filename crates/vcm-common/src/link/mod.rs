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

use can2::Direction;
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

/// The main application's operating state, from the `vcm` wiki page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MainState {
    #[default]
    Off,
    On,
    Ready,
    Drive,
    Charge,
    Fault,
}

/// The fault that latched the monitor, from the `monitor-firmware` wiki
/// page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MonitorFault {
    InterlockOpen,
    MainLost,
    AcceleratorSignal,
    AcceleratorSupply,
    TorqueRequest,
    DirectionChange,
}

impl MonitorFault {
    /// Whether the fault shows that the main application itself
    /// misbehaves. The monitor then takes the main MCU off EV-CAN as well as
    /// cutting safe power. For the other faults the main MCU stays on the
    /// bus.
    pub const fn blames_main(self) -> bool {
        match self {
            Self::MainLost | Self::TorqueRequest | Self::DirectionChange => true,
            Self::InterlockOpen | Self::AcceleratorSignal | Self::AcceleratorSupply => false,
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
    Fault(MonitorFault),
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
}
