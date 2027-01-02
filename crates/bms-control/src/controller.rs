//! The BMS application's state and its step function.

use crate::auxiliary::{ContactCheck, ContactReport};
use crate::balancing::Balancer;
use crate::cell_messages::CellMessages;
use crate::charge::ChargeCounter;
use crate::config::Config;
use crate::contactors::{Conditions, ContactorControl};
use crate::current::CurrentCorrection;
use crate::inputs::{Inputs, Stored};
use crate::limits::CurrentLimits;
use crate::measurements::{Measured, Measurements};
use crate::outputs::Outputs;
use crate::protection::Protection;
use crate::state_of_charge::{ChargeEstimate, ChargeEstimator};
use crate::voltages::{OutputLead, StackCheck};
use aphid_can::{Bms, BmsMeasurements, BmsState, BmsStatus};
use ecu_core::{Application, Fraction, Instant, Milliamperes, SleepRule, SleepStatus};

/// Measures the string current and the charge out of the battery with the
/// shunt in the pack.
#[derive(Debug, Clone)]
struct CurrentMeter {
    correction: CurrentCorrection,
    counter: ChargeCounter,
}

impl CurrentMeter {
    const fn new() -> Self {
        Self {
            correction: CurrentCorrection::new(),
            counter: ChargeCounter::new(),
        }
    }

    /// Takes the currents since the last step. `open` says that every output
    /// has been open since then. The two packs are in series, so no current
    /// flows when those of this one are open. Every current is corrected
    /// here, before anything uses it. Gives the mean, or `None` without a
    /// valid measurement.
    fn step(
        &mut self,
        now: Instant,
        inputs: &Inputs,
        open: bool,
        gain: Fraction,
    ) -> Option<Milliamperes> {
        let currents = inputs.currents.into_iter().flatten();

        self.correction.measure_offset(now, open, currents.clone());
        let mut sum = 0;
        let mut count = 0;
        for raw in currents {
            let current = self.correction.correct(raw, gain);
            if !open {
                self.counter.add_millisecond(current);
            }
            sum += i64::from(current.get());
            count += 1;
        }

        sum.checked_div(count)
            .and_then(|mean| i32::try_from(mean).ok())
            .map(Milliamperes::new)
    }
}

/// The application of one BMS controller. A new one is made at every wake.
#[derive(Debug, Clone)]
pub struct BmsController {
    bms: Bms,
    sleep: SleepRule,
    /// The last step allowed the BMS to sleep.
    may_sleep: bool,
    contactors: ContactorControl,
    contacts: ContactCheck,
    output_lead: OutputLead,
    stack: StackCheck,
    meter: CurrentMeter,
    measurements: Measurements,
    protection: Protection,
    limits: CurrentLimits,
    charge: ChargeEstimator,
    balancer: Balancer,
    messages: CellMessages,
}

impl BmsController {
    /// The application of `bms` as it wakes at `now`, with what is `stored`
    /// in the FRAM.
    pub const fn new(now: Instant, bms: Bms, stored: Stored) -> Self {
        Self {
            bms,
            sleep: SleepRule::new(now),
            may_sleep: false,
            contactors: ContactorControl::new(now, bms),
            contacts: ContactCheck::new(now),
            output_lead: OutputLead::new(stored.output_lead),
            stack: StackCheck::new(),
            meter: CurrentMeter::new(),
            measurements: Measurements::new(),
            protection: Protection::new(),
            limits: CurrentLimits::new(now),
            charge: ChargeEstimator::new(now, stored.charge),
            balancer: Balancer::new(),
            messages: CellMessages::new(now),
        }
    }

    /// The measurements with their ages.
    pub const fn measurements(&self) -> &Measurements {
        &self.measurements
    }

    /// The charge that has left the battery since the start.
    pub const fn charge(&self) -> ChargeCounter {
        self.meter.counter
    }

    /// What to keep in the FRAM until the next wake.
    fn to_store(&self) -> Stored {
        Stored {
            output_lead: self.output_lead.state(),
            charge: self.estimate().copied(),
        }
    }

    /// The state of charge of every cell. `None` until every cell has been
    /// read once.
    pub const fn estimate(&self) -> Option<&ChargeEstimate> {
        self.charge.estimate()
    }
}

impl Application for BmsController {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = Config;

    /// Runs one step at `now`, every 10 ms. The `config` has passed
    /// [`Config::check`].
    fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs {
        // Traffic kept the supply on while the BMS went to sleep. It starts
        // over as after a wake, without the wait of a reset in the bootloader.
        if self.may_sleep {
            *self = Self::new(now, self.bms, self.to_store());
        }

        // As the last step left them, which is how they were while the
        // inputs were measured.
        let before = self.contactors.outputs();
        // Without safe power the contactors release, but then this step also
        // opens the outputs, long before a lead counts as broken.
        let voltages = self
            .output_lead
            .update(now, before.is_closed(), inputs.voltages);

        let current = self
            .meter
            .step(now, inputs, before.is_open(), config.current_gain);
        self.measurements.update_current(now, current);
        // After the current, which the readings of the cells are paired with.
        self.measurements.update_boards(now, &inputs.boards);

        // The cells that were discharged since the last step.
        self.charge.add_balancing(self.balancer.cells());
        self.charge.step(
            now,
            current,
            self.meter.counter,
            &inputs.boards,
            &self.measurements,
            &config.charge,
        );

        // With the limits from the last step, which the VCM has got.
        let verdict = self.protection.step(
            now,
            &self.measurements,
            &self.limits,
            before.is_open(),
            &config.protection,
        );
        let conditions = Conditions {
            safe_power: inputs.safe_power,
            measurements: self.measurements.freshness(now),
            voltages,
            short_circuit: verdict.short_circuit,
            open_overdue: verdict.overdue,
        };
        // With an output on, the request is refused and forgotten. It needs
        // nothing from the VCM, which sleeps with the key off.
        let reset = inputs.received.reset_requested && before.is_open();
        // Every output is off before a reset, and only a new command can
        // switch one on.
        let command = inputs.received.contactor_command.filter(|_| !reset);
        let contactors = self.contactors.step(now, command, conditions);

        // Both limits are zero while the BMS keeps its contactors open or
        // wants them open.
        let sample = match (self.contactors.state(), verdict.open_request) {
            (BmsState::Following, None) => self.measurements.sample(now),
            _ => Measured::Invalid,
        };
        self.limits.step(now, sample, &config.limits);

        let contacts = if config.auxiliary_contacts {
            self.contacts.step(now, contactors.into(), inputs.contacts)
        } else {
            // It starts over if the parameter turns the check on again.
            self.contacts = ContactCheck::new(now);
            ContactReport {
                mismatch: false,
                read: false,
            }
        };
        let balancing = self.balancer.step(
            now,
            self.contactors.balance_to(now),
            &self.measurements,
            &config.balancing,
        );
        let cells = self.measurements.cell_sum(now);
        let due = self.messages.step(now, &self.measurements);

        if inputs.received.keep_awake {
            self.sleep.keep_awake(now);
        }
        let sleep = self.sleep.status(now, !contactors.is_open());
        self.may_sleep = sleep == SleepStatus::MaySleep;
        let stored = self.to_store();

        Outputs {
            contactors,
            sleep,
            status: BmsStatus {
                state: self.contactors.state(),
                contactors,
                safe_power: inputs.safe_power,
                stack_voltage_fault: self.stack.update(now, voltages.stack, cells),
                contact_mismatch: contacts.mismatch,
                open_request: verdict.open_request,
                discharge_limit: self.limits.discharge().into(),
                charge_limit: self.limits.charge().into(),
                state_of_charge: self
                    .estimate()
                    .map(|estimate| estimate.reported(&config.charge)),
            },
            measurements: BmsMeasurements {
                stack: voltages.stack.map(Into::into),
                output: voltages.output.map(Into::into),
                current: current.map(Into::into),
            },
            cell_extremes: due.extremes,
            cell_voltages: due.voltages,
            cell_temperatures: due.temperatures,
            balancing,
            read_contacts: contacts.read,
            output_lead: stored.output_lead,
            charge: stored.charge,
            reset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auxiliary::MainContacts;
    use crate::config::CURRENT_GAIN;
    use crate::current::RawCurrent;
    use crate::inputs::{
        BOARDS, BoardReading, CELLS_PER_BOARD, CellReading, PackVoltages, PerCell, Received,
        SENSORS_PER_BOARD,
    };
    use crate::measurements::Freshness;
    use crate::state_of_charge::CellEstimate;
    use crate::storage::{LeadStore, tests::Memory};
    use crate::voltages::LeadState;
    use aphid_can::{
        AliveCounter, BlockReason, CellVoltage, Celsius, ContactorCommand, Contactors,
        CurrentLimit, Numbered, OpenReason, RearContactors, StateOfCharge, StringCurrent,
        TripReason,
    };
    use ecu_core::{Duration, Millivolts};

    const CLOSED: Contactors = Contactors {
        negative: true,
        positive: true,
        precharge: false,
    };

    const INTACT: Stored = Stored {
        output_lead: Some(LeadState::Intact),
        charge: None,
    };

    const fn raw(milliamperes: i32) -> RawCurrent {
        RawCurrent::new(Milliamperes::new(milliamperes))
    }

    /// Ten milliseconds of a constant current, with safe power, an answer from
    /// every cell board and a command that `contactors` close in both packs.
    fn inputs(contactors: Contactors, milliamperes: i32) -> Inputs {
        let mut inputs = Inputs {
            boards: [BoardReading {
                cells: Some(CellReading {
                    converted: Instant::ZERO,
                    voltages: [CellVoltage::from_millivolts(3_700).unwrap(); CELLS_PER_BOARD],
                }),
                temperatures: Some([Celsius::from_degrees(20).unwrap(); SENSORS_PER_BOARD]),
            }; BOARDS],
            voltages: PackVoltages {
                stack: Some(Millivolts::new(177_600)),
                output: Some(Millivolts::new(177_600)),
            },
            safe_power: true,
            received: Received {
                contactor_command: Some(Numbered {
                    message: ContactorCommand {
                        front: contactors,
                        rear: RearContactors {
                            negative: contactors.negative,
                            positive: contactors.positive,
                        },
                        ..ContactorCommand::default()
                    },
                    counter: AliveCounter::default(),
                }),
                reset_requested: false,
                keep_awake: true,
            },
            ..Inputs::default()
        };
        inputs.currents[..10].fill(Some(raw(milliamperes)));
        inputs
    }

    /// Steps `bms` at `now`, with the alive counter that a command sent every
    /// 10 ms has then, and cells that were converted one step before.
    fn step(bms: &mut BmsController, now: Instant, mut inputs: Inputs, config: &Config) -> Outputs {
        if let Some(command) = &mut inputs.received.contactor_command {
            let count = now.as_millis() / 10;
            command.counter = AliveCounter::new(count as u8);
        }
        for cells in inputs.boards.iter_mut().filter_map(|b| b.cells.as_mut()) {
            cells.converted = now - Duration::from_millis(10);
        }
        bms.step(now, &inputs, config)
    }

    /// Both controllers on one bus, stepped every 10 ms.
    struct Bus {
        now: Instant,
        config: Config,
        front: BmsController,
        rear: BmsController,
        /// The last outputs of each.
        outputs: [Outputs; 2],
    }

    impl Bus {
        fn new() -> Self {
            Self {
                now: Instant::ZERO,
                config: Config::default(),
                front: BmsController::new(Instant::ZERO, Bms::Front, INTACT),
                rear: BmsController::new(Instant::ZERO, Bms::Rear, INTACT),
                outputs: [Outputs::default(); 2],
            }
        }

        /// Commands every contactor open, and closed in the last of `steps`
        /// steps. `offset` is the current that the shunt reads meanwhile.
        fn close_after(&mut self, steps: u32, offset: i32) {
            self.run(steps - 1, inputs(Contactors::OPEN, offset));
            self.run(1, inputs(CLOSED, offset));
            assert_eq!(self.outputs.map(|outputs| outputs.contactors), [CLOSED; 2]);
        }

        /// The auxiliary contacts of contactors that work, if `outputs` asked
        /// for them.
        fn contacts(outputs: &Outputs) -> Option<MainContacts> {
            outputs.read_contacts.then(|| outputs.contactors.into())
        }

        /// Runs `steps` steps with the same `inputs` in both packs.
        fn run(&mut self, steps: u32, inputs: Inputs) {
            self.run_each(steps, [inputs; 2]);
        }

        /// Runs `steps` steps with the inputs of the front and the rear pack.
        fn run_each(&mut self, steps: u32, inputs: [Inputs; 2]) {
            for _ in 0..steps {
                self.now = self.now + Duration::from_millis(10);
                let controllers = [&mut self.front, &mut self.rear];
                for ((bms, inputs), outputs) in
                    controllers.into_iter().zip(inputs).zip(&mut self.outputs)
                {
                    let inputs = Inputs {
                        contacts: Self::contacts(outputs),
                        ..inputs
                    };
                    *outputs = step(bms, self.now, inputs, &self.config);
                }
            }
        }

        /// The charge in mA·s that each has counted.
        fn counted(&self) -> [i64; 2] {
            [&self.front, &self.rear].map(|bms| bms.charge().as_microampere_seconds() / 1_000)
        }
    }

    #[test]
    fn both_controllers_count_the_same_charge() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        // 80 A out for 10 s, then 30 A in for 5 s.
        bus.run(1_000, inputs(CLOSED, 80_000));
        bus.run(500, inputs(CLOSED, -30_000));

        assert_eq!(bus.counted(), [650_000; 2]);
    }

    #[test]
    fn the_offset_is_subtracted() {
        let mut bus = Bus::new();
        bus.close_after(50, 500);
        bus.run(1_000, inputs(CLOSED, 10_500));

        assert_eq!(bus.counted(), [100_000; 2]);
    }

    #[test]
    fn the_counter_stands_still_while_the_contactors_are_open() {
        let mut bus = Bus::new();
        bus.run(1_000, inputs(Contactors::OPEN, 700));
        assert_eq!(bus.counted(), [0; 2]);
    }

    /// The precharge current goes through the shunt too. The rear pack has
    /// no precharge contactor, so it is open in the last case.
    #[test]
    fn any_closed_output_counts() {
        for contactors in [
            Contactors {
                negative: true,
                ..Contactors::OPEN
            },
            Contactors {
                positive: true,
                ..Contactors::OPEN
            },
            Contactors {
                precharge: true,
                ..Contactors::OPEN
            },
        ] {
            let mut bus = Bus::new();
            bus.run(9, inputs(Contactors::OPEN, 0));
            bus.run(1, inputs(contactors, 0));
            bus.run(100, inputs(contactors, 5_000));

            let rear = if contactors.precharge { 0 } else { 5_000 };
            assert_eq!(bus.counted(), [5_000, rear], "{contactors:?}");
        }
    }

    /// The contactors of the front pack stay open, although the VCM still
    /// commands them closed. They close again only from the start of a sequence.
    #[test]
    fn a_front_bms_that_resets_while_driving_closes_nothing() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(100, inputs(CLOSED, 100_000));

        bus.front = BmsController::new(bus.now, Bms::Front, INTACT);
        for _ in 0..200 {
            bus.run(1, inputs(CLOSED, 0));
            let [front, rear] = bus.outputs;
            assert_eq!(front.contactors, Contactors::OPEN);
            assert_eq!(front.status.contactors, Contactors::OPEN);
            assert_eq!(front.status.state, BmsState::Blocked(BlockReason::Started));
            assert_eq!(rear.contactors, CLOSED);
        }

        bus.run(1, inputs(Contactors::OPEN, 0));
        for outputs in bus.outputs {
            assert_eq!(outputs.contactors, Contactors::OPEN);
            assert_eq!(outputs.status.state, BmsState::Following);
        }
        bus.run(1, inputs(CLOSED, 0));
        assert_eq!(bus.outputs[0].contactors, CLOSED);
    }

    /// The `inputs` with a request to reset the BMS.
    fn with_reset(inputs: Inputs) -> Inputs {
        Inputs {
            received: Received {
                reset_requested: true,
                ..inputs.received
            },
            ..inputs
        }
    }

    /// With the key off the VCM sleeps. The BMS hears no command, has no safe
    /// power and stays blocked.
    #[test]
    fn a_reset_request_needs_nothing_from_the_vcm() {
        let mut bus = Bus::new();
        for steps in [0, 100] {
            bus.run(steps, Inputs::default());
            assert!(bus.outputs.iter().all(|outputs| !outputs.reset));
            bus.run(1, with_reset(Inputs::default()));
            for outputs in bus.outputs {
                assert!(outputs.reset);
                assert_eq!(outputs.contactors, Contactors::OPEN);
                let blocked = BmsState::Blocked(BlockReason::Started);
                assert_eq!(outputs.status.state, blocked);
            }
        }
    }

    #[test]
    fn a_reset_request_with_any_output_on_is_refused_and_forgotten() {
        for contactors in [
            CLOSED,
            Contactors {
                negative: true,
                ..Contactors::OPEN
            },
            Contactors {
                positive: true,
                ..Contactors::OPEN
            },
            Contactors {
                precharge: true,
                ..Contactors::OPEN
            },
        ] {
            let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
            let config = Config::default();
            let mut now = Instant::ZERO;
            let mut step = |inputs| {
                now = now + Duration::from_millis(10);
                let outputs = step(&mut front, now, inputs, &config);
                (outputs.reset, outputs.contactors)
            };
            step(inputs(Contactors::OPEN, 0));
            step(inputs(contactors, 0));

            let closed = with_reset(inputs(contactors, 0));
            assert_eq!(step(closed), (false, contactors));
            // Also in the step that switches the outputs off.
            let open = inputs(Contactors::OPEN, 0);
            assert_eq!(step(with_reset(open)), (false, Contactors::OPEN));
            for _ in 0..100 {
                assert_eq!(step(open), (false, Contactors::OPEN));
            }
            assert_eq!(step(with_reset(open)), (true, Contactors::OPEN));
        }
    }

    #[test]
    fn a_reset_request_wins_over_a_close_in_the_same_step() {
        let mut bus = Bus::new();
        bus.run(50, inputs(Contactors::OPEN, 0));
        bus.run(1, with_reset(inputs(CLOSED, 0)));
        for outputs in bus.outputs {
            assert!(outputs.reset);
            assert_eq!(outputs.contactors, Contactors::OPEN);
            assert_eq!(outputs.status.contactors, Contactors::OPEN);
        }
        // Without the request this is the step that closes.
        bus.run(1, inputs(CLOSED, 0));
        assert_eq!(bus.outputs.map(|outputs| outputs.contactors), [CLOSED; 2]);
    }

    /// `inputs` when nothing on Aphid-CAN keeps the BMS awake.
    fn silent(inputs: Inputs) -> Inputs {
        Inputs {
            received: Received::default(),
            ..inputs
        }
    }

    #[test]
    fn a_bms_goes_quiet_after_1_s_and_sleeps_after_5_s() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 0));
        let sleep = |bus: &Bus| bus.outputs.map(|outputs| outputs.sleep);
        let quiet = silent(inputs(CLOSED, 0));
        for (steps, expected) in [
            (99, SleepStatus::Awake),
            (1, SleepStatus::Quiet),
            (399, SleepStatus::Quiet),
            (1, SleepStatus::MaySleep),
        ] {
            bus.run(steps, quiet);
            assert_eq!(sleep(&bus), [expected; 2]);
        }
        // The lost command has opened them long before.
        for outputs in bus.outputs {
            assert_eq!(outputs.contactors, Contactors::OPEN);
        }
    }

    /// The step after the attempt to sleep runs only if the supply stayed on.
    #[test]
    fn a_bms_that_traffic_keeps_on_starts_over_with_what_it_stored() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 50_000));
        bus.run(11, inputs(CLOSED, 640_000));
        let tripped = BmsState::Tripped(TripReason::CurrentHigh);
        assert_eq!(bus.outputs[0].status.state, tripped);

        bus.run(500, silent(inputs(Contactors::OPEN, 0)));
        let [before, _] = bus.outputs;
        assert_eq!(before.sleep, SleepStatus::MaySleep);
        assert_eq!(before.status.state, tripped);
        assert!(bus.counted()[0] > 0);

        let no_cells = Inputs {
            boards: Inputs::default().boards,
            ..silent(inputs(Contactors::OPEN, 0))
        };
        bus.run(1, no_cells);
        let [after, _] = bus.outputs;
        assert_eq!(after.sleep, SleepStatus::Awake);
        let blocked = BmsState::Blocked(BlockReason::Started);
        assert_eq!(after.status.state, blocked);
        assert_eq!(after.output_lead, Some(LeadState::Intact));
        assert_eq!(bus.counted(), [0; 2]);

        // The charge comes from before, halfway to rested cells.
        bus.run(1, inputs(Contactors::OPEN, 0));
        let charge = |outputs: &Outputs| outputs.charge.unwrap().lowest().charge();
        assert!((charge(&bus.outputs[0]) - charge(&before)).abs() < 0.05);
    }

    /// An update may be what repairs the fault.
    #[test]
    fn a_reset_request_is_accepted_after_a_trip() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(11, inputs(CLOSED, 640_000));
        // The VCM still commands the contactors closed.
        bus.run(1, with_reset(inputs(CLOSED, 0)));
        for outputs in bus.outputs {
            let tripped = BmsState::Tripped(TripReason::CurrentHigh);
            assert_eq!(outputs.status.state, tripped);
            assert!(outputs.reset);
            assert_eq!(outputs.contactors, Contactors::OPEN);
        }
    }

    /// The first command and the first answer of the cell boards release it.
    #[test]
    fn the_status_says_what_the_bms_does() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let config = Config::default();
        let open = inputs(Contactors::OPEN, 0);
        let before = Inputs {
            safe_power: false,
            boards: Inputs::default().boards,
            ..open
        };
        let blocked = BmsStatus {
            state: BmsState::Blocked(BlockReason::Started),
            stack_voltage_fault: true,
            contact_mismatch: true,
            open_request: Some(OpenReason::MeasurementLost),
            ..BmsStatus::default()
        };
        let following = BmsStatus {
            state: BmsState::Following,
            safe_power: true,
            stack_voltage_fault: false,
            open_request: None,
            state_of_charge: StateOfCharge::from_half_percent(101),
            ..blocked
        };

        let mut status = |millis, inputs| {
            let now = Instant::from_millis(millis);
            step(&mut front, now, inputs, &config).status
        };
        assert_eq!(status(10, before), blocked);
        // Both limits rise from zero, by 0.5 A in each step.
        let limit = |deciamperes| CurrentLimit::from_deciamperes(deciamperes).unwrap();
        assert_eq!(
            status(20, open),
            BmsStatus {
                discharge_limit: limit(5),
                charge_limit: limit(5),
                ..following
            }
        );
        assert_eq!(
            status(30, inputs(CLOSED, 0)),
            BmsStatus {
                contactors: CLOSED,
                discharge_limit: limit(10),
                charge_limit: limit(10),
                ..following
            }
        );
    }

    #[test]
    fn a_front_bms_blocks_on_a_close_without_precharge() {
        let mut bus = Bus::new();
        let empty = |contactors| Inputs {
            voltages: PackVoltages {
                output: Some(Millivolts::ZERO),
                ..inputs(contactors, 0).voltages
            },
            ..inputs(contactors, 0)
        };
        bus.run(10, empty(Contactors::OPEN));
        bus.run(1, empty(CLOSED));

        let [front, rear] = bus.outputs;
        let blocked = BmsState::Blocked(BlockReason::NotPrecharged);
        assert_eq!(front.status.state, blocked);
        assert_eq!(front.contactors, Contactors::OPEN);
        assert_eq!(rear.contactors, CLOSED);
    }

    /// A mismatch would keep the VCM from closing.
    #[test]
    fn the_contacts_agree_after_the_start_and_after_a_close() {
        let mut bus = Bus::new();
        let mismatch = |bus: &Bus| bus.outputs.map(|outputs| outputs.status.contact_mismatch);
        bus.run(1, inputs(Contactors::OPEN, 0));
        assert_eq!(mismatch(&bus), [true; 2]);
        bus.run(1, inputs(Contactors::OPEN, 0));
        assert_eq!(mismatch(&bus), [false; 2]);
        bus.run(20, inputs(CLOSED, 0));
        assert_eq!(mismatch(&bus), [false; 2]);
    }

    #[test]
    fn a_contactor_that_does_not_open_is_a_mismatch() {
        let config = Config::default();
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let mut outputs = Outputs::default();
        let mut status = |millis, contactors| {
            let inputs = Inputs {
                contacts: outputs.read_contacts.then_some(CLOSED.into()),
                ..inputs(contactors, 0)
            };
            outputs = step(&mut front, Instant::from_millis(millis), inputs, &config);
            outputs.status
        };
        status(10, Contactors::OPEN);
        assert_eq!(status(20, CLOSED).contactors, CLOSED);
        for millis in (30..=100).step_by(10) {
            status(millis, CLOSED);
        }
        assert!(!status(110, CLOSED).contact_mismatch);

        assert!(!status(120, Contactors::OPEN).contact_mismatch);
        for millis in (130..=160).step_by(10) {
            assert!(!status(millis, Contactors::OPEN).contact_mismatch);
        }
        assert!(status(170, Contactors::OPEN).contact_mismatch);
    }

    #[test]
    fn a_parameter_turns_the_contacts_off() {
        let mut bus = Bus::new();
        bus.config.auxiliary_contacts = false;
        for contactors in [Contactors::OPEN, CLOSED] {
            for _ in 0..20 {
                bus.run(1, inputs(contactors, 0));
                for outputs in bus.outputs {
                    assert!(!outputs.status.contact_mismatch);
                    assert!(!outputs.read_contacts);
                }
            }
        }
    }

    #[test]
    fn both_controllers_send_the_corrected_current_and_the_voltages() {
        let mut bus = Bus::new();
        bus.config.current_gain = Fraction::from_percent(105);
        bus.close_after(50, 0);
        bus.run(1, inputs(CLOSED, 100_000));

        let voltage = Some(Millivolts::new(177_600).into());
        let expected = BmsMeasurements {
            stack: voltage,
            output: voltage,
            current: StringCurrent::from_deciamperes(1_050),
        };
        assert_eq!(
            bus.outputs.map(|outputs| outputs.measurements),
            [expected; 2]
        );
    }

    /// An old current would look new to a receiver.
    #[test]
    fn a_current_that_was_not_measured_is_sent_as_unknown() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let config = Config::default();
        let measured = inputs(Contactors::OPEN, 0);
        step(&mut front, Instant::from_millis(10), measured, &config);
        let missing = Inputs {
            currents: Inputs::default().currents,
            ..measured
        };
        let outputs = step(&mut front, Instant::from_millis(20), missing, &config);

        assert_eq!(outputs.measurements.current, None);
    }

    /// The commands stop, so that both block while they carry current.
    #[test]
    fn a_block_sets_both_limits_to_zero_at_once() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 50_000));
        let limits = |bus: &Bus| {
            bus.outputs.map(|outputs| {
                let status = outputs.status;
                [status.discharge_limit, status.charge_limit].map(CurrentLimit::as_deciamperes)
            })
        };
        assert_eq!(limits(&bus), [[2_500, 1_000]; 2]);

        let mut lost = inputs(CLOSED, 50_000);
        lost.received.contactor_command = None;
        bus.run(9, lost);
        assert_eq!(limits(&bus), [[2_500, 1_000]; 2]);
        bus.run(1, lost);
        for outputs in bus.outputs {
            let blocked = BmsState::Blocked(BlockReason::CommandLost);
            assert_eq!(outputs.status.state, blocked);
        }
        assert_eq!(limits(&bus), [[0, 0]; 2]);
    }

    /// One missed reading of the cells changes nothing, and from 250 ms the
    /// limits fall.
    #[test]
    fn stale_cells_lower_the_limits() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 0));
        let silent = Inputs {
            boards: Inputs::default().boards,
            ..inputs(CLOSED, 0)
        };
        for (steps, expected) in [(24, 2_500), (1, 2_450), (24, 1_250), (1, 0)] {
            bus.run(steps, silent);
            for outputs in bus.outputs {
                let limit = outputs.status.discharge_limit;
                assert_eq!(limit.as_deciamperes(), expected);
            }
        }
    }

    /// The inputs with one cell at `millivolts`.
    fn with_cell(contactors: Contactors, millivolts: u16) -> Inputs {
        let mut inputs = inputs(contactors, 0);
        if let Some(cells) = &mut inputs.boards[4].cells {
            cells.voltages[3] = CellVoltage::from_millivolts(millivolts).unwrap();
        }
        inputs
    }

    /// Each BMS looks after its own pack.
    #[test]
    fn a_trip_opens_the_outputs_in_the_same_step_until_the_fault_clear() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 0));
        let short_circuit = [inputs(CLOSED, 0), inputs(CLOSED, 640_000)];
        bus.run_each(10, short_circuit);
        assert_eq!(bus.outputs[1].contactors, CLOSED);
        bus.run_each(1, short_circuit);

        let [front, rear] = bus.outputs;
        let tripped = BmsState::Tripped(TripReason::CurrentHigh);
        assert_eq!(front.contactors, CLOSED);
        assert_eq!(front.status.open_request, None);
        assert_eq!(rear.contactors, Contactors::OPEN);
        assert_eq!(rear.status.state, tripped);
        assert_eq!(rear.status.discharge_limit, CurrentLimit::ZERO);
        assert_eq!(rear.status.charge_limit, CurrentLimit::ZERO);

        let mut clear = inputs(Contactors::OPEN, 0);
        bus.run(10, clear);
        assert_eq!(bus.outputs[1].status.state, tripped);
        if let Some(command) = &mut clear.received.contactor_command {
            command.message.fault_clear = true;
        }
        bus.run(1, clear);
        assert_eq!(bus.outputs[1].status.state, BmsState::Following);
    }

    #[test]
    fn an_ignored_open_request_trips_after_1500_ms() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 0));
        for step in 0..150 {
            bus.run(1, with_cell(CLOSED, 4_160));
            for outputs in bus.outputs {
                let status = outputs.status;
                assert_eq!(status.open_request, Some(OpenReason::CellVoltageHigh));
                assert_eq!(status.state, BmsState::Following, "{step}");
                assert_eq!(status.discharge_limit, CurrentLimit::ZERO);
                assert_eq!(status.charge_limit, CurrentLimit::ZERO);
                assert_eq!(outputs.contactors, CLOSED);
            }
        }
        bus.run(1, with_cell(CLOSED, 4_160));
        for outputs in bus.outputs {
            let ignored = BmsState::Tripped(TripReason::OpenRequestIgnored);
            assert_eq!(outputs.status.state, ignored);
            assert_eq!(outputs.contactors, Contactors::OPEN);
        }
    }

    #[test]
    fn an_open_request_that_the_vcm_follows_does_not_trip() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(149, with_cell(CLOSED, 4_160));
        bus.run(200, with_cell(Contactors::OPEN, 4_160));
        for outputs in bus.outputs {
            assert_eq!(outputs.status.state, BmsState::Following);
            let request = Some(OpenReason::CellVoltageHigh);
            assert_eq!(outputs.status.open_request, request);
        }
        bus.run(1, inputs(Contactors::OPEN, 0));
        assert_eq!(bus.outputs[0].status.open_request, None);
    }

    /// Two BMS controllers that differ only in what the FRAM held, through every
    /// kind of open request and a trip.
    #[test]
    fn a_wrong_state_of_charge_changes_no_protection() {
        let stored = |charge| Stored {
            charge: ChargeEstimate::new(
                [[CellEstimate::new(charge, 0.0).unwrap(); CELLS_PER_BOARD]; BOARDS],
                0.0,
            ),
            ..INTACT
        };
        let mut warm = inputs(CLOSED, 0);
        warm.boards[1].temperatures = Some([Celsius::from_degrees(56).unwrap(); 2]);
        let silent = Inputs {
            boards: Inputs::default().boards,
            ..inputs(CLOSED, 0)
        };
        for fault in [
            with_cell(CLOSED, 4_160),
            with_cell(CLOSED, 2_990),
            warm,
            silent,
            inputs(CLOSED, 330_000),
            inputs(CLOSED, 400_000),
        ] {
            let run = |charge| {
                let mut bus = Bus::new();
                bus.front = BmsController::new(Instant::ZERO, Bms::Front, stored(charge));
                let mut results = Vec::new();
                for (steps, inputs) in [
                    (50, inputs(Contactors::OPEN, 0)),
                    (1_000, inputs(CLOSED, 0)),
                    (300, fault),
                ] {
                    for _ in 0..steps {
                        bus.run(1, inputs);
                        results.push(bus.outputs[0]);
                    }
                }
                results
            };
            let reported = |outputs: &Outputs| outputs.status.state_of_charge;
            let protection = |outputs: &Outputs| Outputs {
                status: BmsStatus {
                    state_of_charge: None,
                    ..outputs.status
                },
                charge: None,
                ..*outputs
            };
            let [empty, full] = [0.0, 1.0].map(run);

            assert!(
                empty
                    .iter()
                    .zip(&full)
                    .any(|(a, b)| reported(a) != reported(b))
            );
            assert!(empty.iter().map(protection).eq(full.iter().map(protection)));
            let last = full.last().unwrap().status;
            assert!(matches!(last.state, BmsState::Tripped(_)), "{last:?}");
        }
    }

    /// A broken shunt lead reads the same. With the smallest gain the current
    /// is still above the limit.
    #[test]
    fn a_short_circuit_trips_after_100_ms() {
        let mut bus = Bus::new();
        bus.config.current_gain = CURRENT_GAIN.min;
        assert_eq!(bus.config.check(), Ok(()));
        bus.close_after(50, 0);
        bus.run(1_000, inputs(CLOSED, 0));
        bus.run(10, inputs(CLOSED, 640_000));
        assert_eq!(bus.outputs.map(|outputs| outputs.contactors), [CLOSED; 2]);
        bus.run(1, inputs(CLOSED, 640_000));
        for outputs in bus.outputs {
            let tripped = BmsState::Tripped(TripReason::CurrentHigh);
            assert_eq!(outputs.status.state, tripped);
        }
    }

    /// The cells are at 3.700 V. Each case ends the balancing in one BMS or in
    /// both.
    #[test]
    fn it_balances_only_while_it_follows_a_command_with_a_target() {
        let with_target = |mut inputs: Inputs| {
            if let Some(command) = &mut inputs.received.contactor_command {
                command.message.balance_to = CellVoltage::from_millivolts(3_690);
            }
            inputs
        };
        let closed = with_target(inputs(CLOSED, 0));
        let on = [[true; CELLS_PER_BOARD]; BOARDS];
        let off = PerCell::default();
        let balancing = |bus: &Bus| bus.outputs.map(|outputs| outputs.balancing);
        let silent = Inputs {
            received: Received::default(),
            ..closed
        };
        let without_power = Inputs {
            safe_power: false,
            ..closed
        };

        for (ending, steps) in [
            (inputs(CLOSED, 0), 1),
            (silent, 10),
            (without_power, 1),
            // A trip after 100 ms, but the balancing ends with the current.
            (with_target(inputs(CLOSED, 400_000)), 1),
        ] {
            let mut bus = Bus::new();
            bus.close_after(50, 0);
            // Without a target first, so that only the rest passes.
            bus.run(6_000, inputs(CLOSED, 0));
            assert_eq!(balancing(&bus), [off; 2]);
            bus.run(1, closed);
            assert_eq!(balancing(&bus), [on; 2]);

            bus.run(steps - 1, ending);
            assert_eq!(balancing(&bus), [on; 2]);
            bus.run(1, ending);
            assert_eq!(balancing(&bus), [off; 2]);
        }
    }

    /// The current has gone, but the trip stays until it is cleared.
    #[test]
    fn a_tripped_bms_does_not_balance() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(20, inputs(CLOSED, 400_000));
        let mut closed = inputs(CLOSED, 0);
        if let Some(command) = &mut closed.received.contactor_command {
            command.message.balance_to = CellVoltage::from_millivolts(3_690);
        }
        bus.run(7_000, closed);

        for outputs in bus.outputs {
            assert!(matches!(outputs.status.state, BmsState::Tripped(_)));
            assert_eq!(outputs.balancing, PerCell::default());
        }
    }

    /// The next close is refused, also after a reset with the stored fault.
    #[test]
    fn a_broken_output_lead_is_stored_and_refuses_the_next_close() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        let broken = |contactors| Inputs {
            voltages: PackVoltages {
                output: Some(Millivolts::ZERO),
                ..inputs(contactors, 0).voltages
            },
            ..inputs(contactors, 0)
        };
        bus.run(15, broken(CLOSED));
        assert_eq!(bus.outputs[0].output_lead, INTACT.output_lead);
        bus.run(1, broken(CLOSED));

        let [front, _] = bus.outputs;
        assert_eq!(front.output_lead, Some(LeadState::Broken));
        assert_eq!(front.measurements.output, None);
        // The VCM opens the contactors, not the BMS.
        assert_eq!(front.contactors, CLOSED);

        let mut memory = Memory::filled(0);
        LeadStore::new()
            .save(&mut memory, front.output_lead)
            .unwrap();
        bus.front = BmsController::new(
            bus.now,
            Bms::Front,
            Stored {
                output_lead: LeadStore::new().load(&mut memory),
                ..INTACT
            },
        );
        bus.run(10, inputs(Contactors::OPEN, 0));
        assert_eq!(bus.outputs[0].measurements.output, None);
        bus.run(1, inputs(CLOSED, 0));
        assert_eq!(
            bus.outputs[0].status.state,
            BmsState::Blocked(BlockReason::NotPrecharged)
        );
    }

    /// The contactors release without safe power, and the output falls.
    #[test]
    fn a_lost_safe_power_is_not_a_broken_lead() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(50, inputs(CLOSED, 0));
        let released = Inputs {
            safe_power: false,
            voltages: PackVoltages {
                output: Some(Millivolts::ZERO),
                ..inputs(CLOSED, 0).voltages
            },
            ..inputs(CLOSED, 0)
        };
        bus.run(100, released);

        for outputs in bus.outputs {
            assert_eq!(outputs.output_lead, INTACT.output_lead);
        }
    }

    #[test]
    fn a_stack_voltage_that_differs_from_the_cells_is_a_fault() {
        let mut bus = Bus::new();
        let wrong = Inputs {
            voltages: PackVoltages {
                stack: Some(Millivolts::new(170_000)),
                ..inputs(Contactors::OPEN, 0).voltages
            },
            ..inputs(Contactors::OPEN, 0)
        };
        for (inputs, steps, expected) in [
            (wrong, 10, true),
            (inputs(Contactors::OPEN, 0), 1, false),
            (wrong, 100, false),
            (wrong, 1, true),
        ] {
            bus.run(steps, inputs);
            let faults = bus
                .outputs
                .map(|outputs| outputs.status.stack_voltage_fault);
            assert_eq!(faults, [expected; 2]);
        }
    }

    /// From the frames on the bus, where one has a wrong CRC.
    #[test]
    fn a_command_with_a_wrong_crc_does_not_release_the_block() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let command = aphid_can::Message::ContactorCommand(ContactorCommand::default());
        let frame = command.encode(AliveCounter::new(1));
        let mut wrong = frame;
        wrong[7] ^= 1;

        for (millis, data, expected) in [
            (10, wrong, BmsState::Blocked(BlockReason::Started)),
            (20, frame, BmsState::Following),
        ] {
            let mut inputs = Inputs {
                received: Received::default(),
                ..inputs(Contactors::OPEN, 0)
            };
            if let Ok((message, counter)) =
                aphid_can::Message::decode(aphid_can::CONTACTOR_COMMAND_ID, &data)
            {
                inputs.received.receive_aphid_can(message, counter);
            }
            let outputs = front.step(Instant::from_millis(millis), &inputs, &Config::default());
            assert_eq!(outputs.status.state, expected);
        }
    }

    #[test]
    fn a_millisecond_without_a_measurement_adds_nothing() {
        let mut half = inputs(CLOSED, 100_000);
        half.currents[..5].fill(None);
        let mut bus = Bus::new();
        bus.close_after(10, 0);
        bus.run(100, half);

        assert_eq!(bus.counted(), [50_000; 2]);
    }

    #[test]
    fn a_late_step_takes_every_current() {
        let mut late = inputs(CLOSED, 100_000);
        late.currents.fill(Some(raw(100_000)));
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        for (millis, inputs) in [
            (0, inputs(Contactors::OPEN, 0)),
            (10, inputs(CLOSED, 0)),
            (30, late),
        ] {
            let now = Instant::from_millis(millis);
            step(&mut front, now, inputs, &Config::default());
        }

        assert_eq!(front.charge().as_microampere_seconds(), 2_000_000);
    }

    /// One hour at 100.007 A, of which the gain leaves a part of 1 mA in every
    /// millisecond.
    #[test]
    fn both_controllers_count_with_the_gain() {
        for (hundredths, expected) in [(9_500, 342_023_940), (10_500, 378_026_460)] {
            let mut bus = Bus::new();
            bus.config.current_gain = Fraction::from_hundredths_of_percent(hundredths);
            assert_eq!(bus.config.check(), Ok(()));
            bus.close_after(50, 0);
            // The current limit has to rise first.
            bus.run(200, inputs(CLOSED, 0));
            bus.run(360_000, inputs(CLOSED, 100_007));

            assert_eq!(bus.counted(), [expected; 2]);
        }
    }

    /// The limits and the trips get the same corrected current as the counter,
    /// also while the contactors are open.
    #[test]
    fn the_front_bms_measures_the_corrected_mean_current() {
        let config = Config {
            current_gain: Fraction::from_percent(105),
            ..Config::default()
        };
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        for count in 0..30 {
            let now = Instant::from_millis(count * 10);
            step(&mut front, now, inputs(Contactors::OPEN, 400), &config);
        }

        let mut half = inputs(CLOSED, 100_400);
        half.currents[5..10].fill(Some(raw(200_400)));
        let now = Instant::from_millis(300);
        step(&mut front, now, half, &config);

        assert_eq!(
            front.measurements().current(now),
            Measured::Valid(Milliamperes::new(157_500))
        );
    }

    /// Each BMS depends only on its own shunt.
    #[test]
    fn a_lost_shunt_leaves_the_other_pack_valid() {
        let working = inputs(CLOSED, 50_000);
        let lost = Inputs {
            currents: Inputs::default().currents,
            ..working
        };
        for (each, expected) in [
            ([lost, working], [Freshness::Invalid, Freshness::Valid]),
            ([working, lost], [Freshness::Valid, Freshness::Invalid]),
        ] {
            let mut bus = Bus::new();
            bus.close_after(50, 0);
            bus.run(1_000, working);
            bus.run_each(50, each);

            let freshness =
                [&bus.front, &bus.rear].map(|bms| bms.measurements().freshness(bus.now));
            assert_eq!(freshness, expected);
            for (outputs, freshness) in bus.outputs.into_iter().zip(freshness) {
                let limit = outputs.status.discharge_limit;
                assert_eq!(limit > CurrentLimit::ZERO, freshness == Freshness::Valid);
            }
        }
    }

    /// Two shunts never read exactly the same.
    #[test]
    fn each_bms_counts_the_current_of_its_own_shunt() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run_each(100, [inputs(CLOSED, 100_000), inputs(CLOSED, 98_000)]);

        assert_eq!(bus.counted(), [100_000, 98_000]);
    }
}
