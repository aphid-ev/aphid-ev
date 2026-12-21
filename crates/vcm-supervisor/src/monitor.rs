//! Checks the monitor MCU runs on the main MCU's behaviour. Each check takes
//! the time of the control cycle, so tests drive time by passing `now`.

use crate::throttle::{Throttle, ThrottleError};
use ecu_core::{Duration, Instant, Timeout};
use ev_can::Message;

#[derive(Debug, PartialEq)]
pub enum MonitorError {
    Throttle(ThrottleError),
    Timeout,
}

/// Reads the accelerator pedal independently of the main MCU. A bad reading
/// counts as zero throttle until no good reading has come for `timeout`,
/// then it is an error.
pub struct ThrottleMonitor<'a> {
    throttle: &'a Throttle,
    timeout: Timeout,
}

impl<'a> ThrottleMonitor<'a> {
    /// A monitor that counts from `now` as if a good reading had just come.
    pub fn new(throttle: &'a Throttle, timeout: Duration, now: Instant) -> Self {
        Self {
            throttle,
            timeout: Timeout::started(now, timeout),
        }
    }

    /// The throttle position at `now`, from the two sensor voltages in
    /// millivolts.
    pub fn check(&mut self, now: Instant, sensor1: u16, sensor2: u16) -> Result<u16, MonitorError> {
        match self.throttle.position(sensor1, sensor2) {
            Err(err) if self.timeout.is_expired(now) => Err(MonitorError::Throttle(err)),
            Err(_) => Ok(0),
            Ok(position) => {
                self.timeout.restart(now);
                Ok(position)
            }
        }
    }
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

    #[test]
    fn throttle_errors_are_tolerated_until_the_timeout() {
        let throttle = Throttle::new((1000, 2000), (3000, 4000), 1500);
        let mut monitor = ThrottleMonitor::new(&throttle, TIMEOUT, ms(0));

        assert_eq!(monitor.check(ms(0), 500, 3500), Ok(0));
        assert_eq!(monitor.check(ms(10), 500, 3500), Ok(0));
        assert_eq!(
            monitor.check(ms(20), 500, 3500),
            Err(MonitorError::Throttle(ThrottleError::SensorOutOfRange))
        );

        assert_eq!(monitor.check(ms(30), 1500, 3500), Ok(32767));
    }

    #[test]
    fn a_good_reading_resets_the_throttle_timeout() {
        let throttle = Throttle::new((1000, 2000), (3000, 4000), 1500);
        let mut monitor = ThrottleMonitor::new(&throttle, TIMEOUT, ms(0));

        assert_eq!(monitor.check(ms(10), 500, 3500), Ok(0));
        assert_eq!(monitor.check(ms(20), 1500, 3500), Ok(32767));
        assert_eq!(monitor.check(ms(30), 500, 3500), Ok(0));
    }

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
