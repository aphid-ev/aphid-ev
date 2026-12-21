//! Checks the monitor MCU runs on the main MCU's behaviour. Each check takes
//! the time of the control cycle, so tests drive time by passing `now`.

use ecu_core::{Duration, Instant, Timeout};
use ev_can::Message;

#[derive(Debug, PartialEq)]
pub enum MonitorError {
    Timeout,
}

/// Watches the main MCU's torque requests on EV-CAN. It is an error when no
/// valid request has arrived for `timeout`.
///
/// Incomplete: it does not yet compare the requested torque with the
/// throttle position.
pub struct TorqueMonitor {
    frame_timeout: Timeout,
}

impl TorqueMonitor {
    /// A monitor that counts from `now` as if a request had just come.
    pub fn new(frame_timeout: Duration, now: Instant) -> Self {
        Self {
            frame_timeout: Timeout::started(now, frame_timeout),
        }
    }

    pub fn check(&self, now: Instant) -> Result<(), MonitorError> {
        if self.frame_timeout.is_expired(now) {
            return Err(MonitorError::Timeout);
        }
        Ok(())
    }

    /// Feed every decoded EV-CAN message with the time it arrived. Torque
    /// requests restart the timeout; other messages are ignored.
    pub fn message(&mut self, now: Instant, message: &Message) {
        if let Message::TorqueRequest { .. } = message {
            self.frame_timeout.restart(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const TIMEOUT: Duration = Duration::from_millis(20);

    /// The prototype never reset the timeout, so it reported an error ten
    /// ticks after start however often requests arrived.
    #[test]
    fn torque_requests_keep_the_monitor_alive() {
        let mut monitor = TorqueMonitor::new(TIMEOUT, ms(0));
        let request = Message::TorqueRequest {
            torque: 0,
            counter: 0,
        };

        for now in (10..=100).step_by(10) {
            assert_eq!(monitor.check(ms(now)), Ok(()));
            monitor.message(ms(now), &request);
        }
    }

    #[test]
    fn missing_torque_requests_time_out() {
        let mut monitor = TorqueMonitor::new(TIMEOUT, ms(0));

        assert_eq!(monitor.check(ms(10)), Ok(()));
        monitor.message(ms(15), &Message::VcmKeepalive2);
        assert_eq!(monitor.check(ms(20)), Err(MonitorError::Timeout));
    }
}
