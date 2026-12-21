//! Messages on the serial link between the VCM's main and monitor MCUs,
//! encoded with postcard. The two MCUs are flashed separately, so this is a
//! wire format: changing it is a breaking change.

use serde::{Deserialize, Serialize};

/// The buffer size needed to receive either message: their worst-case
/// postcard encoding.
pub const MONITOR_MESSAGE_BUFFER_SIZE: usize = 32;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MonitorError {
    PingError,
    AcceleratorError,
    TorqueRequestError,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MainError {
    AcceleratorError,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MonitorState {
    Operational,
    Error(MonitorError),
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MainState {
    #[default]
    Operational,
    Error(MainError),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitorToMain {
    pub ping: u64,
    pub state: MonitorState,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MainToMonitor {
    pub pong: u64,
    pub state: MainState,
    pub accelerator: u16,
    pub high_side_on: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_to_main() {
        let msg = MonitorToMain {
            ping: 12345,
            state: MonitorState::Error(MonitorError::PingError),
        };

        let mut buf = [0u8; MONITOR_MESSAGE_BUFFER_SIZE];

        let bytes = postcard::to_slice(&msg, &mut buf).unwrap();

        let msg_out: MonitorToMain = postcard::from_bytes(bytes).unwrap();

        assert_eq!(msg.ping, msg_out.ping);
        assert_eq!(msg.state, msg_out.state);
    }

    #[test]
    fn main_to_monitor() {
        let msg = MainToMonitor {
            pong: 12345,
            state: MainState::Error(MainError::AcceleratorError),
            accelerator: 54321,
            high_side_on: true,
        };

        let mut buf = [0u8; MONITOR_MESSAGE_BUFFER_SIZE];

        let bytes = postcard::to_slice(&msg, &mut buf).unwrap();

        let msg_out: MainToMonitor = postcard::from_bytes(bytes).unwrap();

        assert_eq!(msg.pong, msg_out.pong);
        assert_eq!(msg.state, msg_out.state);
        assert_eq!(msg.accelerator, msg_out.accelerator);
        assert_eq!(msg.high_side_on, msg_out.high_side_on);
    }
}
