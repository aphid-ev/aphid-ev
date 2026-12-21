//! Checks the monitor MCU runs on the main MCU's behaviour. Each check takes
//! the time of the control cycle, so tests drive time by passing `now`.

use ecu_core::{Duration, Instant};
use ev_can::Message;

/// How long the monitor waits for a torque request whose counter has
/// advanced, from the `monitor-firmware` wiki page.
pub const TORQUE_REQUEST_TIMEOUT: Duration = Duration::from_millis(100);

/// A torque request on EV-CAN, read back by the monitor. The CRC has been
/// checked when the frame was decoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TorqueRequest {
    pub torque: i16,
    /// The frame's sequence counter, 0 to 3.
    pub counter: u8,
}

impl TryFrom<Message> for TorqueRequest {
    /// The message, when it is not a torque request.
    type Error = Message;

    fn try_from(message: Message) -> Result<Self, Message> {
        match message {
            Message::TorqueRequest { torque, counter } => Ok(Self { torque, counter }),
            other => Err(other),
        }
    }
}

/// Watches the main MCU's torque requests on EV-CAN.
///
/// A request counts only when its counter differs from the one before it,
/// so a main MCU that resends one frame is found. A jump by more than one
/// still counts, because the monitor misses a frame when two arrive in one
/// step. The first request after reset has nothing to compare with and
/// does not count.
///
/// Incomplete: the limits on the requested torque are added with 6y59.ej.
#[derive(Debug, Clone)]
pub struct TorqueMonitor {
    /// The counter of the last request received, counted or not.
    counter: Option<u8>,
    /// When a request last counted. `None` until one has.
    counted_at: Option<Instant>,
}

impl TorqueMonitor {
    /// A monitor that has seen no request yet.
    pub const fn new() -> Self {
        Self {
            counter: None,
            counted_at: None,
        }
    }

    /// Feed the newest torque request since the last step, with the time
    /// of the step.
    pub fn receive(&mut self, now: Instant, request: TorqueRequest) {
        if self
            .counter
            .is_some_and(|counter| counter != request.counter)
        {
            self.counted_at = Some(now);
        }
        self.counter = Some(request.counter);
    }

    /// True while a request has counted within [`TORQUE_REQUEST_TIMEOUT`]
    /// before `now`.
    pub fn is_fresh(&self, now: Instant) -> bool {
        self.counted_at
            .is_some_and(|counted_at| now - counted_at < TORQUE_REQUEST_TIMEOUT)
    }
}

impl Default for TorqueMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn request(counter: u8) -> TorqueRequest {
        TorqueRequest { torque: 0, counter }
    }

    #[test]
    fn it_starts_without_a_fresh_request() {
        let monitor = TorqueMonitor::new();
        assert!(!monitor.is_fresh(ms(0)));
    }

    #[test]
    fn the_first_request_does_not_count() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(0));
        assert!(!monitor.is_fresh(ms(0)));

        monitor.receive(ms(10), request(1));
        assert!(monitor.is_fresh(ms(10)));
    }

    /// Several rounds of the counter, through the wrap from 3 to 0.
    #[test]
    fn an_advancing_counter_keeps_the_requests_fresh() {
        let mut monitor = TorqueMonitor::new();
        for step in 0..20u8 {
            let now = ms(u32::from(step) * 10);
            monitor.receive(now, request(step % 4));
            if step > 0 {
                assert!(monitor.is_fresh(now), "step {step}");
            }
        }
    }

    /// The monitor reads the newest frame of a step, so a frame can be
    /// skipped.
    #[test]
    fn a_skipped_counter_value_counts() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(3));
        monitor.receive(ms(10), request(1));
        assert!(monitor.is_fresh(ms(10)));
    }

    #[test]
    fn a_repeated_counter_times_out() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(2));
        monitor.receive(ms(10), request(3));
        for now in (20..=100).step_by(10) {
            monitor.receive(ms(now), request(3));
            assert!(monitor.is_fresh(ms(now)), "{now} ms");
        }

        monitor.receive(ms(110), request(3));
        assert!(!monitor.is_fresh(ms(110)));
    }

    #[test]
    fn missing_requests_time_out() {
        let mut monitor = TorqueMonitor::new();
        monitor.receive(ms(0), request(0));
        monitor.receive(ms(10), request(1));

        assert!(monitor.is_fresh(ms(100)));
        assert!(!monitor.is_fresh(ms(110)));
    }

    #[test]
    fn only_torque_requests_convert() {
        let message = Message::TorqueRequest {
            torque: -5,
            counter: 2,
        };
        assert_eq!(
            TorqueRequest::try_from(message),
            Ok(TorqueRequest {
                torque: -5,
                counter: 2
            })
        );
        assert_eq!(
            TorqueRequest::try_from(Message::VcmKeepalive2),
            Err(Message::VcmKeepalive2)
        );
    }
}
