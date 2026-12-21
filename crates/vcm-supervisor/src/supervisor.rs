//! The monitor application's state and its step function, from the
//! `monitor-firmware` wiki page: the states Init, Active and Fault.
//!
//! A fault latches. The only way out of Fault is a new [`Supervisor`],
//! which the binary makes at reset, so a key cycle is what clears it.

use crate::accelerator::AcceleratorCheck;
use crate::monitor::{TorqueMonitor, TorqueRequest};
use ecu_core::{Application, Instant};
use vcm_common::link::{
    Accelerator, Link, MainToMonitor, MonitorFault, MonitorState, MonitorToMain,
};

/// Everything the monitor reads in one step. The monitor uses only its own
/// inputs, even where the main MCU reads the same signal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inputs {
    /// High while the HV interlock loop is closed.
    pub interlock: bool,
    /// ACCEL 1, ACCEL 2 and the sensor supply at the monitor's ADC pins.
    pub accelerator: Accelerator,
    /// The newest message from the main MCU since the last step, decoded
    /// and with a good CRC. `None` when none arrived.
    pub main: Option<MainToMonitor>,
    /// The newest torque request on EV-CAN since the last step, decoded and
    /// with a good CRC. `None` when none arrived.
    pub torque_request: Option<TorqueRequest>,
}

/// Every output of the monitor MCU. The binary applies all of it each step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outputs {
    /// SAFE PWR, the high side of the contactor coils. On only in Active.
    pub safe_power: bool,
    /// The standby pin of the main MCU's CAN1 transceiver, true for
    /// standby. Set in Fault when the fault blames the main MCU, see
    /// [`MonitorFault::blames_main`].
    pub main_can1_standby: bool,
    /// The reset pin of the main MCU, true to hold it in reset. The monitor
    /// does not use it yet, so it stays released.
    pub main_reset: bool,
    /// The message to the main MCU.
    pub main: MonitorToMain,
}

/// The monitor application. A new one is made at every reset.
#[derive(Debug, Clone)]
pub struct Supervisor {
    state: MonitorState,
    /// The link to the main MCU. The main MCU may take its time to start:
    /// it is lost only once it has been present, and the monitor stays in
    /// Init until then.
    main: Link<MainToMonitor>,
    accelerator: AcceleratorCheck,
    torque: TorqueMonitor,
}

impl Supervisor {
    /// The application as it starts at `now`, in Init.
    pub const fn new(now: Instant) -> Self {
        Self {
            state: MonitorState::Init,
            main: Link::new(now, None),
            accelerator: AcceleratorCheck::new(),
            torque: TorqueMonitor::new(),
        }
    }

    /// The state after the last step.
    pub const fn state(&self) -> MonitorState {
        self.state
    }

    /// Whether the monitor may switch safe power on: the interlock loop is
    /// closed, the pedal is released and the main MCU's torque requests
    /// are fresh. A broken wire can read as a released pedal, so the
    /// accelerator also has to be plausible at this step, not only free of a
    /// confirmed fault.
    fn may_activate(&self, now: Instant, inputs: &Inputs) -> bool {
        inputs.interlock
            && self.torque.is_fresh(now)
            && !AcceleratorCheck::signal_implausible(&inputs.accelerator)
            && !AcceleratorCheck::supply_out_of_range(&inputs.accelerator)
            && AcceleratorCheck::is_released(&inputs.accelerator)
    }
}

impl Application for Supervisor {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = ();

    /// Runs one step at `now`, every 10 ms. The monitor has no parameters;
    /// its limits are constants.
    fn step(&mut self, now: Instant, inputs: &Inputs, _config: &()) -> Outputs {
        if let Some(message) = inputs.main {
            self.main.receive(now, message);
        }
        if let Some(request) = inputs.torque_request {
            self.torque.receive(now, request);
        }
        // The filters run in every state, so a condition that started in
        // Init has its time counted once the monitor is active.
        let accelerator = self.accelerator.update(now, &inputs.accelerator);
        let request = self.main.latest(now).map(|main| main.safe_power_request);

        self.state = match self.state {
            MonitorState::Init => {
                if request == Some(true) && self.may_activate(now, inputs) {
                    MonitorState::Active
                } else {
                    MonitorState::Init
                }
            }
            MonitorState::Active => {
                // In the order of the wiki page; the first one present is
                // the one reported.
                let fault = [
                    (MonitorFault::InterlockOpen, !inputs.interlock),
                    (MonitorFault::MainLost, request.is_none()),
                    (MonitorFault::AcceleratorSignal, accelerator.signal),
                    (MonitorFault::AcceleratorSupply, accelerator.supply),
                    (MonitorFault::TorqueRequest, !self.torque.is_fresh(now)),
                ]
                .into_iter()
                .find_map(|(fault, present)| present.then_some(fault));

                match (fault, request) {
                    (Some(fault), _) => MonitorState::Fault(fault),
                    (None, Some(false)) => MonitorState::Init,
                    (None, _) => MonitorState::Active,
                }
            }
            MonitorState::Fault(fault) => MonitorState::Fault(fault),
        };

        let safe_power = self.state == MonitorState::Active;
        Outputs {
            safe_power,
            main_can1_standby: matches!(self.state, MonitorState::Fault(fault) if fault.blames_main()),
            main_reset: false,
            main: MonitorToMain {
                header: self.main.send(),
                state: self.state,
                safe_power,
                interlock: inputs.interlock,
                accelerator: inputs.accelerator,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Millivolts;
    use proptest::prelude::*;
    use vcm_common::link::MainState;

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    /// The accelerator at the pins for a healthy pedal at `position` per
    /// mille of its travel, with a 5 V supply.
    fn pedal(position: u32) -> Accelerator {
        let signal1 = 5_000 * (100 + position * 8 / 10) / 1000;
        Accelerator {
            signal1: Millivolts::new(signal1),
            signal2: Millivolts::new(5_000 - signal1),
            supply: Millivolts::new(5_000),
        }
        .at_pins()
    }

    /// What the main MCU sends on EV-CAN at one step.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Torque {
        /// A torque request with the next counter.
        Advancing,
        /// The last torque request again.
        Frozen,
        /// No torque request.
        Silent,
    }

    /// What the main MCU does at one step.
    #[derive(Debug, Clone, Copy)]
    struct Main {
        /// Whether its message reaches the monitor.
        sends: bool,
        safe_power_request: bool,
        torque: Torque,
    }

    const REQUESTING: Main = Main {
        sends: true,
        safe_power_request: true,
        torque: Torque::Advancing,
    };
    const RELEASING: Main = Main {
        sends: true,
        safe_power_request: false,
        torque: Torque::Advancing,
    };
    const SILENT: Main = Main {
        sends: false,
        safe_power_request: false,
        torque: Torque::Silent,
    };

    /// The monitor with the main MCU's end of the link. The main MCU
    /// receives every message the monitor sends.
    struct Bench {
        supervisor: Supervisor,
        link: Link<MonitorToMain>,
        from_monitor: Option<MonitorToMain>,
        /// The counter of the last torque request the main MCU sent.
        counter: u8,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                supervisor: Supervisor::new(ms(0)),
                link: Link::new(ms(0), None),
                from_monitor: None,
                counter: 0,
            }
        }

        fn step(&mut self, now: u32, main: Main, interlock: bool, pedal: Accelerator) -> Outputs {
            if let Some(message) = self.from_monitor {
                self.link.receive(ms(now), message);
            }
            let message = MainToMonitor {
                header: self.link.send(),
                state: MainState::Ready,
                safe_power_request: main.safe_power_request,
                accelerator: pedal,
            };
            let inputs = Inputs {
                interlock,
                accelerator: pedal,
                main: main.sends.then_some(message),
                torque_request: self.torque_request(main.torque),
            };
            let outputs = self.supervisor.step(ms(now), &inputs, &());
            self.from_monitor = Some(outputs.main);
            outputs
        }

        /// The torque request the main MCU sends on EV-CAN this step.
        fn torque_request(&mut self, torque: Torque) -> Option<TorqueRequest> {
            if torque == Torque::Advancing {
                self.counter = (self.counter + 1) % 4;
            }
            (torque != Torque::Silent).then_some(TorqueRequest {
                torque: 0,
                counter: self.counter,
            })
        }

        /// Steps every 10 ms from `from` up to and including `to`, and
        /// returns the outputs of the last step.
        fn run(
            &mut self,
            from: u32,
            to: u32,
            main: Main,
            interlock: bool,
            pedal: Accelerator,
        ) -> Outputs {
            let mut outputs = Outputs::default();
            for now in (from..=to).step_by(10) {
                outputs = self.step(now, main, interlock, pedal);
            }
            outputs
        }

        fn state(&self) -> MonitorState {
            self.supervisor.state()
        }

        /// A monitor that is active at 100 ms, with the link running.
        fn active() -> Self {
            let mut bench = Self::new();
            bench.run(0, 90, RELEASING, true, pedal(0));
            let outputs = bench.step(100, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), MonitorState::Active);
            assert!(outputs.safe_power);
            bench
        }
    }

    #[test]
    fn it_starts_in_init_with_safe_power_off() {
        let mut bench = Bench::new();
        let outputs = bench.step(0, RELEASING, true, pedal(0));

        assert_eq!(bench.state(), MonitorState::Init);
        assert!(!outputs.safe_power);
        assert!(!outputs.main_can1_standby);
        assert!(!outputs.main_reset);
    }

    #[test]
    fn init_to_active_on_a_safe_power_request() {
        let mut bench = Bench::new();
        bench.run(0, 90, RELEASING, true, pedal(0));
        let outputs = bench.step(100, REQUESTING, true, pedal(0));

        assert_eq!(bench.state(), MonitorState::Active);
        assert!(outputs.safe_power);
        assert_eq!(outputs.main.state, MonitorState::Active);
        assert!(outputs.main.safe_power);
    }

    /// The first message carries no echo, so it does not count.
    #[test]
    fn a_request_that_does_not_count_is_refused() {
        let mut bench = Bench::new();
        bench.step(0, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Init);

        bench.step(10, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    #[test]
    fn the_request_is_refused_while_the_interlock_is_open() {
        let mut bench = Bench::new();
        let outputs = bench.run(0, 1_000, REQUESTING, false, pedal(0));

        assert_eq!(bench.state(), MonitorState::Init);
        assert!(!outputs.safe_power);

        bench.step(1_010, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    #[test]
    fn the_request_is_refused_while_the_pedal_is_pressed() {
        let mut bench = Bench::new();
        bench.run(0, 1_000, REQUESTING, true, pedal(130));
        assert_eq!(bench.state(), MonitorState::Init);

        bench.step(1_010, REQUESTING, true, pedal(120));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    /// An open ACCEL 1 wire reads 0 V, below the released window.
    #[test]
    fn the_request_is_refused_while_the_accelerator_is_implausible() {
        let open_signal = Accelerator {
            signal1: Millivolts::ZERO,
            ..pedal(0)
        };
        let low_supply = Accelerator {
            signal1: Millivolts::new(400),
            signal2: Millivolts::new(3_600),
            supply: Millivolts::new(4_000),
        }
        .at_pins();
        for readings in [open_signal, low_supply] {
            let mut bench = Bench::new();
            bench.step(0, REQUESTING, true, readings);
            bench.step(10, REQUESTING, true, readings);
            assert_eq!(bench.state(), MonitorState::Init, "{readings:?}");
        }
    }

    /// Faults in Init refuse the request but do not latch.
    #[test]
    fn a_fault_condition_in_init_does_not_latch() {
        let mut bench = Bench::new();
        bench.run(0, 500, SILENT, false, Accelerator::default());
        assert_eq!(bench.state(), MonitorState::Init);

        bench.run(510, 520, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    #[test]
    fn active_to_init_when_the_main_application_releases_safe_power() {
        let mut bench = Bench::active();
        let outputs = bench.step(110, RELEASING, true, pedal(0));

        assert_eq!(bench.state(), MonitorState::Init);
        assert!(!outputs.safe_power);
        assert!(!outputs.main_can1_standby);

        bench.step(120, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    /// A pedal pressed while active is normal driving.
    #[test]
    fn a_pressed_pedal_keeps_the_monitor_active() {
        let mut bench = Bench::active();
        let outputs = bench.run(110, 2_000, REQUESTING, true, pedal(1000));

        assert_eq!(bench.state(), MonitorState::Active);
        assert!(outputs.safe_power);
    }

    #[test]
    fn an_open_interlock_faults_at_once() {
        let mut bench = Bench::active();
        let outputs = bench.step(110, REQUESTING, false, pedal(0));

        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::InterlockOpen)
        );
        assert!(!outputs.safe_power);
        assert!(!outputs.main_can1_standby);
    }

    #[test]
    fn a_silent_main_application_is_lost_after_100_ms() {
        let mut bench = Bench::active();
        bench.run(110, 190, SILENT, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);

        let outputs = bench.step(200, SILENT, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Fault(MonitorFault::MainLost));
        assert!(!outputs.safe_power);
        assert!(outputs.main_can1_standby);
    }

    /// The main MCU still sends, but no longer receives: its echo stays at
    /// the last message it got.
    #[test]
    fn a_main_application_that_does_not_receive_is_lost() {
        let mut bench = Bench::active();
        // The main MCU receives the monitor's message of 100 ms, and
        // nothing after it. Its first message echoes that one and counts.
        if let Some(message) = bench.from_monitor {
            bench.link.receive(ms(110), message);
        }
        let header = bench.link.send();
        let echo = header.echo;
        let mut sequence = header.sequence;
        let mut deaf = |now: u32, bench: &mut Bench| {
            sequence = sequence.next();
            let message = MainToMonitor {
                header: vcm_common::link::Header { sequence, echo },
                safe_power_request: true,
                ..MainToMonitor::default()
            };
            let torque_request = bench.torque_request(Torque::Advancing);
            bench.supervisor.step(
                ms(now),
                &Inputs {
                    interlock: true,
                    accelerator: pedal(0),
                    main: Some(message),
                    torque_request,
                },
                &(),
            )
        };

        for now in (110..=200).step_by(10) {
            deaf(now, &mut bench);
        }
        assert_eq!(bench.state(), MonitorState::Active);
        deaf(210, &mut bench);
        assert_eq!(bench.state(), MonitorState::Fault(MonitorFault::MainLost));
    }

    #[test]
    fn a_faulty_accelerator_signal_faults_after_100_ms() {
        let open = Accelerator {
            signal2: Millivolts::ZERO,
            ..pedal(0)
        };
        let mut bench = Bench::active();
        bench.run(110, 200, REQUESTING, true, open);
        assert_eq!(bench.state(), MonitorState::Active);

        let outputs = bench.step(210, REQUESTING, true, open);
        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::AcceleratorSignal)
        );
        assert!(!outputs.safe_power);
        assert!(!outputs.main_can1_standby);
    }

    #[test]
    fn a_faulty_accelerator_supply_faults_after_100_ms() {
        let high = Accelerator {
            signal1: Millivolts::new(560),
            signal2: Millivolts::new(5_040),
            supply: Millivolts::new(5_600),
        }
        .at_pins();
        let mut bench = Bench::active();
        bench.run(110, 200, REQUESTING, true, high);
        assert_eq!(bench.state(), MonitorState::Active);

        bench.step(210, REQUESTING, true, high);
        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::AcceleratorSupply)
        );
    }

    /// A main MCU that resends one torque request, or sends none, while it
    /// still runs the link.
    #[test]
    fn the_request_is_refused_without_advancing_torque_requests() {
        for torque in [Torque::Frozen, Torque::Silent] {
            let main = Main {
                torque,
                ..REQUESTING
            };
            let mut bench = Bench::new();
            bench.run(0, 1_000, main, true, pedal(0));
            assert_eq!(bench.state(), MonitorState::Init, "{torque:?}");

            // After silence, the first request has nothing to compare with.
            bench.run(1_010, 1_020, REQUESTING, true, pedal(0));
            assert_eq!(bench.state(), MonitorState::Active, "{torque:?}");
        }
    }

    #[test]
    fn a_frozen_torque_counter_faults_after_100_ms() {
        let frozen = Main {
            torque: Torque::Frozen,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, frozen, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);

        let outputs = bench.step(200, frozen, true, pedal(0));
        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::TorqueRequest)
        );
        assert!(!outputs.safe_power);
        assert!(outputs.main_can1_standby);
    }

    #[test]
    fn missing_torque_requests_fault_after_100_ms() {
        let silent = Main {
            torque: Torque::Silent,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, silent, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);

        bench.step(200, silent, true, pedal(0));
        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::TorqueRequest)
        );
    }

    /// Requests that stop advancing for less than the timeout.
    #[test]
    fn a_short_freeze_does_not_fault() {
        let frozen = Main {
            torque: Torque::Frozen,
            ..REQUESTING
        };
        let mut bench = Bench::active();
        bench.run(110, 190, frozen, true, pedal(0));
        bench.run(200, 1_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    /// A fault and a release in the same step: the fault wins.
    #[test]
    fn a_fault_wins_over_a_release() {
        let mut bench = Bench::active();
        bench.step(110, RELEASING, false, pedal(0));

        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::InterlockOpen)
        );
    }

    #[test]
    fn an_intermittent_fault_latches() {
        let mut bench = Bench::active();
        bench.step(110, REQUESTING, false, pedal(0));
        let outputs = bench.run(120, 5_000, REQUESTING, true, pedal(0));

        assert_eq!(
            bench.state(),
            MonitorState::Fault(MonitorFault::InterlockOpen)
        );
        assert!(!outputs.safe_power);
    }

    #[test]
    fn a_latched_fault_stays_through_a_release_and_a_new_request() {
        let mut bench = Bench::active();
        bench.run(110, 200, SILENT, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Fault(MonitorFault::MainLost));

        bench.run(210, 1_000, RELEASING, true, pedal(0));
        let outputs = bench.run(1_010, 2_000, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Fault(MonitorFault::MainLost));
        assert!(!outputs.safe_power);
        assert!(outputs.main_can1_standby);
        assert_eq!(
            outputs.main.state,
            MonitorState::Fault(MonitorFault::MainLost)
        );
    }

    #[test]
    fn a_reset_clears_the_fault() {
        let mut bench = Bench::active();
        bench.step(110, REQUESTING, false, pedal(0));
        assert!(matches!(bench.state(), MonitorState::Fault(_)));

        let mut bench = Bench::new();
        bench.run(0, 10, REQUESTING, true, pedal(0));
        assert_eq!(bench.state(), MonitorState::Active);
    }

    #[test]
    fn only_faults_that_blame_the_main_application_take_it_off_ev_can() {
        assert!(MonitorFault::MainLost.blames_main());
        assert!(MonitorFault::TorqueRequest.blames_main());
        assert!(MonitorFault::DirectionChange.blames_main());
        assert!(!MonitorFault::InterlockOpen.blames_main());
        assert!(!MonitorFault::AcceleratorSignal.blames_main());
        assert!(!MonitorFault::AcceleratorSupply.blames_main());
    }

    #[test]
    fn the_message_to_the_main_mcu_carries_the_inputs() {
        let mut bench = Bench::new();
        let outputs = bench.step(0, RELEASING, false, pedal(500));

        assert_eq!(outputs.main.state, MonitorState::Init);
        assert!(!outputs.main.safe_power);
        assert!(!outputs.main.interlock);
        assert_eq!(outputs.main.accelerator, pedal(500));
    }

    /// One step of arbitrary inputs: whether the main MCU's message
    /// arrives, what it requests, the interlock, and the readings at the
    /// pins. Most readings are a healthy pedal, so the monitor gets to
    /// Active often.
    fn arbitrary_step() -> impl Strategy<Value = (Main, bool, Accelerator)> {
        let torque = prop_oneof![
            3 => Just(Torque::Advancing),
            1 => Just(Torque::Frozen),
            1 => Just(Torque::Silent),
        ];
        let main = (any::<bool>(), any::<bool>(), torque).prop_map(
            |(sends, safe_power_request, torque)| Main {
                sends,
                safe_power_request,
                torque,
            },
        );
        let accelerator = prop_oneof![
            3 => (0..=1000u32).prop_map(pedal),
            1 => (0..=3_300u32, 0..=3_300u32, 0..=3_300u32).prop_map(|(a, b, c)| Accelerator {
                signal1: Millivolts::new(a),
                signal2: Millivolts::new(b),
                supply: Millivolts::new(c),
            }),
        ];
        (main, prop::bool::weighted(0.9), accelerator)
    }

    proptest! {
        #[test]
        fn safe_power_is_never_on_with_the_interlock_open(
            steps in prop::collection::vec(arbitrary_step(), 1..200),
        ) {
            let mut bench = Bench::new();
            for (index, (main, interlock, accelerator)) in steps.into_iter().enumerate() {
                let now = u32::try_from(index).unwrap() * 10;
                let outputs = bench.step(now, main, interlock, accelerator);
                prop_assert!(interlock || !outputs.safe_power);
                prop_assert_eq!(outputs.safe_power, bench.state() == MonitorState::Active);
                prop_assert!(!outputs.main_reset);
            }
        }
    }
}
