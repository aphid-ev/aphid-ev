//! The main application's state and its step function.

use crate::config::Config;
use crate::fault::{self, Fault, Faults, Reaction};
use crate::inputs::{Inputs, Received};
use crate::outputs::Outputs;
use ecu_core::{Duration, Heartbeat, HeartbeatStatus, Instant};

/// How long a unit may be silent: the monitor, each BMS and the inverter.
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(100);
/// How long each BMS has after wake to send its first fast status.
pub const BMS_FIRST_STATUS: Duration = Duration::from_millis(500);

/// The main application. A new one is made at every wake, which is how a
/// key cycle clears the latched faults.
#[derive(Debug, Clone)]
pub struct Vcm {
    faults: Faults,
    monitor: Heartbeat,
    inverter: Heartbeat,
    front_bms: Heartbeat,
    rear_bms: Heartbeat,
    torque_counter: u8,
}

impl Vcm {
    /// The application as it wakes at `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            faults: Faults::new(),
            // The monitor runs from the same wake, so it gets no grace.
            monitor: Heartbeat::new(now, Some(HEARTBEAT_TIMEOUT), HEARTBEAT_TIMEOUT),
            // The inverter is powered through the EV relay and is only
            // tracked from its first status.
            inverter: Heartbeat::new(now, None, HEARTBEAT_TIMEOUT),
            front_bms: Heartbeat::new(now, Some(BMS_FIRST_STATUS), HEARTBEAT_TIMEOUT),
            rear_bms: Heartbeat::new(now, Some(BMS_FIRST_STATUS), HEARTBEAT_TIMEOUT),
            torque_counter: 0,
        }
    }

    /// Runs one step at `now`, every 10 ms. `config` has passed
    /// [`Config::check`].
    pub fn step(&mut self, now: Instant, inputs: &Inputs, _config: &Config) -> Outputs {
        self.receive(now, &inputs.received);
        let active = self.active_faults(now, inputs);
        self.faults.latch(active);

        let mut outputs = Outputs::default();
        outputs.ev_can.torque_request.counter = self.torque_counter;
        self.torque_counter = (self.torque_counter + 1) & 0x03;
        outputs
    }

    /// The faults latched since wake.
    pub fn faults(&self) -> Faults {
        self.faults
    }

    /// The most severe reaction among the latched faults.
    pub fn reaction(&self) -> Option<Reaction> {
        fault::reaction(&self.faults)
    }

    fn receive(&mut self, now: Instant, received: &Received) {
        if received.monitor.is_some() {
            self.monitor.receive(now);
        }
        if received.inverter_status.is_some() {
            self.inverter.receive(now);
        }
        if received.front_bms.is_some() {
            self.front_bms.receive(now);
        }
        if received.rear_bms.is_some() {
            self.rear_bms.receive(now);
        }
    }

    /// The faults whose cause is present at `now`.
    fn active_faults(&self, now: Instant, inputs: &Inputs) -> Faults {
        let mut active = Faults::new();
        active.raise_if(Fault::InterlockOpen, !inputs.switches.interlock);
        active.raise_if(
            Fault::MonitorLost,
            matches!(
                self.monitor.status(now),
                HeartbeatStatus::Missing | HeartbeatStatus::Lost
            ),
        );
        active.raise_if(
            Fault::InverterLost,
            self.inverter.status(now) == HeartbeatStatus::Lost,
        );
        for (heartbeat, lost, missing) in [
            (&self.front_bms, Fault::FrontBmsLost, Fault::FrontBmsMissing),
            (&self.rear_bms, Fault::RearBmsLost, Fault::RearBmsMissing),
        ] {
            match heartbeat.status(now) {
                HeartbeatStatus::Lost => active.raise(lost),
                HeartbeatStatus::Missing => active.raise(missing),
                HeartbeatStatus::Waiting | HeartbeatStatus::Present => {}
            }
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bms::BmsFastStatus;
    use crate::inputs::InverterStatus;
    use vcm_common::link::{MonitorState, MonitorToMain};

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const MONITOR: MonitorToMain = MonitorToMain {
        ping: 0,
        state: MonitorState::Operational,
    };

    /// Inputs with the interlock closed and every unit reporting.
    fn healthy() -> Inputs {
        let mut inputs = Inputs::default();
        inputs.switches.interlock = true;
        inputs.received = Received {
            inverter_status: Some(InverterStatus::default()),
            front_bms: Some(BmsFastStatus::default()),
            rear_bms: Some(BmsFastStatus::default()),
            monitor: Some(MONITOR),
        };
        inputs
    }

    /// Steps every 10 ms from `from` up to and including `to`.
    fn run(vcm: &mut Vcm, from: u32, to: u32, inputs: impl Fn(u32) -> Inputs) {
        for now in (from..=to).step_by(10) {
            vcm.step(ms(now), &inputs(now), &Config::default());
        }
    }

    #[test]
    fn a_healthy_car_has_no_fault() {
        let mut vcm = Vcm::new(ms(0));
        run(&mut vcm, 0, 2_000, |_| healthy());

        assert!(vcm.faults().is_empty());
        assert_eq!(vcm.reaction(), None);
    }

    #[test]
    fn an_open_interlock_opens_at_once() {
        let mut vcm = Vcm::new(ms(0));
        let mut inputs = healthy();
        inputs.switches.interlock = false;
        vcm.step(ms(0), &inputs, &Config::default());

        assert!(vcm.faults().contains(Fault::InterlockOpen));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    #[test]
    fn a_fault_stays_latched_when_its_cause_goes() {
        let mut vcm = Vcm::new(ms(0));
        let mut open = healthy();
        open.switches.interlock = false;
        vcm.step(ms(0), &open, &Config::default());
        run(&mut vcm, 10, 1_000, |_| healthy());

        assert_eq!(vcm.faults(), Faults::only(Fault::InterlockOpen));
    }

    #[test]
    fn a_silent_monitor_is_lost_after_100_ms() {
        let mut vcm = Vcm::new(ms(0));
        let without_monitor = |_| Inputs {
            received: Received {
                monitor: None,
                ..healthy().received
            },
            ..healthy()
        };
        run(&mut vcm, 0, 90, without_monitor);
        assert!(vcm.faults().is_empty());

        run(&mut vcm, 100, 100, without_monitor);
        assert_eq!(vcm.faults(), Faults::only(Fault::MonitorLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    #[test]
    fn a_monitor_that_stops_is_lost_100_ms_after_its_last_message() {
        let mut vcm = Vcm::new(ms(0));
        run(&mut vcm, 0, 500, |_| healthy());
        let without_monitor = |_| Inputs {
            received: Received {
                monitor: None,
                ..healthy().received
            },
            ..healthy()
        };

        run(&mut vcm, 510, 590, without_monitor);
        assert!(vcm.faults().is_empty());
        run(&mut vcm, 600, 600, without_monitor);
        assert_eq!(vcm.faults(), Faults::only(Fault::MonitorLost));
    }

    #[test]
    fn a_bms_that_never_reports_blocks_the_close() {
        let mut vcm = Vcm::new(ms(0));
        let without_rear = |_| Inputs {
            received: Received {
                rear_bms: None,
                ..healthy().received
            },
            ..healthy()
        };
        run(&mut vcm, 0, 490, without_rear);
        assert!(vcm.faults().is_empty());

        run(&mut vcm, 500, 500, without_rear);
        assert_eq!(vcm.faults(), Faults::only(Fault::RearBmsMissing));
        assert_eq!(vcm.reaction(), Some(Reaction::NoClose));
    }

    #[test]
    fn a_bms_that_stops_reporting_opens_both_packs() {
        let mut vcm = Vcm::new(ms(0));
        run(&mut vcm, 0, 1_000, |_| healthy());
        let without_front = |_| Inputs {
            received: Received {
                front_bms: None,
                ..healthy().received
            },
            ..healthy()
        };

        run(&mut vcm, 1_010, 1_090, without_front);
        assert!(vcm.faults().is_empty());
        run(&mut vcm, 1_100, 1_100, without_front);
        assert_eq!(vcm.faults(), Faults::only(Fault::FrontBmsLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ImmediateOpen));
    }

    #[test]
    fn the_inverter_is_only_tracked_from_its_first_status() {
        let mut vcm = Vcm::new(ms(0));
        let without_inverter = |_| Inputs {
            received: Received {
                inverter_status: None,
                ..healthy().received
            },
            ..healthy()
        };
        run(&mut vcm, 0, 5_000, without_inverter);
        assert!(vcm.faults().is_empty());

        run(&mut vcm, 5_010, 5_010, |_| healthy());
        run(&mut vcm, 5_020, 5_100, without_inverter);
        assert!(vcm.faults().is_empty());
        run(&mut vcm, 5_110, 5_110, without_inverter);
        assert_eq!(vcm.faults(), Faults::only(Fault::InverterLost));
        assert_eq!(vcm.reaction(), Some(Reaction::ControlledOpen));
    }

    #[test]
    fn a_new_wake_clears_the_faults() {
        let mut vcm = Vcm::new(ms(0));
        let mut open = healthy();
        open.switches.interlock = false;
        vcm.step(ms(0), &open, &Config::default());
        assert!(!vcm.faults().is_empty());

        let mut vcm = Vcm::new(ms(60_000));
        vcm.step(ms(60_000), &healthy(), &Config::default());
        assert!(vcm.faults().is_empty());
    }

    #[test]
    fn every_step_sends_zero_torque_with_an_advancing_counter() {
        let mut vcm = Vcm::new(ms(0));
        let counters: Vec<_> = (0..6)
            .map(|step| {
                let outputs = vcm.step(ms(step * 10), &healthy(), &Config::default());
                assert_eq!(outputs.ev_can.torque_request.torque, 0);
                outputs.ev_can.torque_request.counter
            })
            .collect();

        assert_eq!(counters, [0, 1, 2, 3, 0, 1]);
    }

    #[test]
    fn the_outputs_stay_off() {
        let mut vcm = Vcm::new(ms(0));
        let outputs = vcm.step(ms(0), &healthy(), &Config::default());

        assert_eq!(outputs.pins, Outputs::default().pins);
        assert_eq!(outputs.front_bms, Outputs::default().front_bms);
        assert_eq!(outputs.rear_bms, Outputs::default().rear_bms);
    }
}
