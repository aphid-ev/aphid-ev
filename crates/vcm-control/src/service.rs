//! The service mode, and the gateway between Aphid-CAN and EV-CAN that exists only in
//! it, from the `main-firmware` wiki page.
//!
//! Safety-relevant: the gateway is the only way from the service socket to EV-CAN,
//! where the inverter takes torque requests. It has a list of what passes, and not
//! of what is stopped. It is open only with the contactors open.

use boot_protocol::{
    BLOCK_DATA_BASE_ID, CATCH_BASE_ID, COMMAND_BASE_ID, NodeId, RESET_REQUEST_BASE_ID, RESPONSE_ID,
    WAKEUP_ID,
};
use ecu_core::{Duration, Instant, Timeout};
use ev_can::{INVERTER_DIAGNOSTIC_ANSWER_ID, INVERTER_DIAGNOSTIC_REQUEST_ID};

/// The service mode ends when the service tool has sent nothing for its job for
/// this long.
pub const SERVICE_TIMEOUT: Duration = Duration::from_secs(5);

/// A CAN bus of the VCM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// EV-CAN, with the inverter, the charger and the supervisor.
    EvCan,
    /// With the service socket.
    AphidCan,
}

/// What a service tool does with a unit on EV-CAN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Job {
    /// The diagnostics of the inverter, for the resolver offset.
    Inverter,
    /// An update of the supervisor, through its bootloader.
    Supervisor,
}

impl Job {
    /// The job that a frame from `bus` with the standard identifier `id` belongs
    /// to. This is the whole list of what the gateway can pass.
    pub const fn of(bus: Bus, id: u16) -> Option<Self> {
        const SUPERVISOR: u16 = NodeId::VCM_SUPERVISOR.get() as u16;
        const CATCH: u16 = CATCH_BASE_ID + SUPERVISOR;
        const COMMAND: u16 = COMMAND_BASE_ID + SUPERVISOR;
        const BLOCK_DATA: u16 = BLOCK_DATA_BASE_ID + SUPERVISOR;
        const RESET_REQUEST: u16 = RESET_REQUEST_BASE_ID + SUPERVISOR;

        match (bus, id) {
            (Bus::AphidCan, INVERTER_DIAGNOSTIC_REQUEST_ID)
            | (Bus::EvCan, INVERTER_DIAGNOSTIC_ANSWER_ID) => Some(Self::Inverter),
            (Bus::AphidCan, CATCH | COMMAND | BLOCK_DATA | RESET_REQUEST)
            | (Bus::EvCan, WAKEUP_ID | RESPONSE_ID) => Some(Self::Supervisor),
            _ => None,
        }
    }
}

/// Which frames pass between the buses until the next step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Gateway {
    /// None.
    #[default]
    Closed,
    /// Those of one job.
    Open(Job),
}

impl Gateway {
    /// The bus to send a received frame on, or `None` if it does not pass.
    pub fn forward(self, from: Bus, id: u16) -> Option<Bus> {
        let job = Job::of(from, id)?;
        (self == Self::Open(job)).then_some(match from {
            Bus::EvCan => Bus::AphidCan,
            Bus::AphidCan => Bus::EvCan,
        })
    }
}

/// What has arrived for the service mode since the last step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ServiceFrames {
    /// The job of the newest frame from the service tool that belongs to one.
    pub requested: Option<Job>,
}

impl ServiceFrames {
    /// Takes the identifier of a frame from Aphid-CAN.
    pub fn receive_aphid_can(&mut self, id: u16) {
        self.requested = Job::of(Bus::AphidCan, id).or(self.requested);
    }
}

/// The service mode. From its start the application acts as with the key off,
/// apart from the EV relay, so the contactors open and stay open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceMode {
    Off,
    Running {
        job: Job,
        /// Runs from the last frame of the service tool for the job.
        silence: Timeout,
    },
    /// The job is done. The contactors stay open until the key has been off, so
    /// that they do not close while someone works on the car.
    Ended,
}

impl ServiceMode {
    /// Runs one step. `allowed` is whether a job may start, and `key` is true in
    /// RUN and START.
    ///
    /// A frame of the other job does not interrupt the one that runs. The
    /// service tool repeats it, and its job starts when the first one has ended.
    pub fn step(&mut self, now: Instant, frames: &ServiceFrames, allowed: bool, key: bool) {
        *self = match *self {
            Self::Running { job, mut silence } => {
                if frames.requested == Some(job) {
                    silence.restart(now);
                }
                if silence.is_expired(now) {
                    Self::Ended
                } else {
                    Self::Running { job, silence }
                }
            }
            Self::Off | Self::Ended if allowed && let Some(job) = frames.requested => {
                Self::Running {
                    job,
                    silence: Timeout::started(now, SERVICE_TIMEOUT),
                }
            }
            Self::Ended if key => Self::Ended,
            Self::Off | Self::Ended => Self::Off,
        };
    }

    /// Whether the contactors have to be open.
    pub fn is_active(self) -> bool {
        self != Self::Off
    }

    /// The job that runs.
    pub const fn job(self) -> Option<Job> {
        match self {
            Self::Running { job, .. } => Some(job),
            Self::Off | Self::Ended => None,
        }
    }

    /// Whether the EV relay has to be on, where `key` decides outside a job.
    ///
    /// The inverter needs it to answer. While the supervisor is updated it is off, so
    /// that the inverter and the charger stay out of the update.
    pub const fn needs_ev_relay(self, key: bool) -> bool {
        match self.job() {
            Some(Job::Inverter) => true,
            Some(Job::Supervisor) => false,
            None => key,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const NOTHING: ServiceFrames = ServiceFrames { requested: None };

    const fn asking(job: Job) -> ServiceFrames {
        ServiceFrames {
            requested: Some(job),
        }
    }

    /// Every identifier that passes in one direction.
    fn passing(gateway: Gateway, from: Bus) -> Vec<u16> {
        (0..=0x7ff)
            .filter(|&id| gateway.forward(from, id).is_some())
            .collect()
    }

    /// The identifiers are written out, so that a change of a constant shows.
    #[test]
    fn only_the_frames_of_the_job_pass() {
        let inverter = Gateway::Open(Job::Inverter);
        assert_eq!(passing(inverter, Bus::AphidCan), [0x784]);
        assert_eq!(passing(inverter, Bus::EvCan), [0x78c]);

        let supervisor = Gateway::Open(Job::Supervisor);
        assert_eq!(
            passing(supervisor, Bus::AphidCan),
            [0x7b4, 0x7d4, 0x7e4, 0x7f4]
        );
        assert_eq!(passing(supervisor, Bus::EvCan), [0x7ef, 0x7ff]);

        for bus in [Bus::EvCan, Bus::AphidCan] {
            assert_eq!(passing(Gateway::Closed, bus), []);
        }
    }

    #[test]
    fn a_frame_goes_to_the_other_bus() {
        let gateway = Gateway::Open(Job::Inverter);
        assert_eq!(gateway.forward(Bus::AphidCan, 0x784), Some(Bus::EvCan));
        assert_eq!(gateway.forward(Bus::EvCan, 0x78c), Some(Bus::AphidCan));
    }

    #[test]
    fn a_frame_of_no_job_does_not_replace_a_request() {
        let mut frames = ServiceFrames::default();
        for id in [0x1d4, 0x784, 0x7b0, 0x7ef] {
            frames.receive_aphid_can(id);
        }
        assert_eq!(frames, asking(Job::Inverter));
    }

    #[test]
    fn it_ends_5_s_after_the_last_frame_of_its_job() {
        let mut service = ServiceMode::Off;
        service.step(ms(0), &asking(Job::Inverter), true, true);
        service.step(ms(4_000), &asking(Job::Inverter), true, true);
        // A frame of the other job does not count.
        service.step(ms(8_990), &asking(Job::Supervisor), true, true);
        assert_eq!(service.job(), Some(Job::Inverter));
        service.step(ms(9_000), &asking(Job::Supervisor), true, true);
        assert_eq!(service, ServiceMode::Ended);
        // Now it does.
        service.step(ms(9_010), &asking(Job::Supervisor), true, true);
        assert_eq!(service.job(), Some(Job::Supervisor));
    }

    #[test]
    fn only_a_key_that_is_off_after_the_end_lets_the_contactors_close() {
        let mut service = ServiceMode::Off;
        service.step(ms(0), &asking(Job::Inverter), true, true);
        service.step(ms(1_000), &NOTHING, true, false);
        service.step(ms(5_000), &NOTHING, true, true);
        assert_eq!(service, ServiceMode::Ended);
        service.step(ms(60_000), &NOTHING, true, true);
        assert!(service.is_active());
        service.step(ms(60_010), &NOTHING, true, false);
        assert_eq!(service, ServiceMode::Off);
    }

    #[test]
    fn a_refused_request_is_forgotten() {
        let mut service = ServiceMode::Off;
        service.step(ms(0), &asking(Job::Supervisor), false, true);
        service.step(ms(10), &NOTHING, true, true);
        assert_eq!(service, ServiceMode::Off);
    }

    #[test]
    fn a_job_decides_over_the_ev_relay() {
        for key in [false, true] {
            for (job, relay) in [(Job::Inverter, true), (Job::Supervisor, false)] {
                let mut service = ServiceMode::Off;
                service.step(ms(0), &asking(job), true, key);
                assert_eq!(service.needs_ev_relay(key), relay);
            }
            assert_eq!(ServiceMode::Off.needs_ev_relay(key), key);
            assert_eq!(ServiceMode::Ended.needs_ev_relay(key), key);
        }
    }
}
