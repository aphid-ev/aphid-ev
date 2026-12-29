//! The BMS application's state and its step function.

use crate::auxiliary::{ContactCheck, ContactReport};
use crate::charge::{ChargeCounter, ChargeReceiver, ChargeUpdate};
use crate::config::Config;
use crate::contactors::{Conditions, ContactorControl};
use crate::current::CurrentCorrection;
use crate::inputs::Inputs;
use crate::limits::CurrentLimits;
use crate::measurements::{Measured, Measurements};
use crate::outputs::Outputs;
use crate::voltages::{LeadState, OutputLead, StackCheck};
use can2::{Bms, BmsMeasurements, BmsState, BmsStatus, STRING_CHARGE_PERIOD_MS, StringCharge};
use ecu_core::filter::Timeout;
use ecu_core::{Application, Duration, Fraction, Instant, Milliamperes};

/// Measures the string current and the charge out of the battery with the
/// shunt, which only the front BMS has.
#[derive(Debug, Clone)]
struct CurrentMeter {
    correction: CurrentCorrection,
    counter: ChargeCounter,
    send: Timeout,
}

/// What the shunt gave in one step.
struct MeterReading {
    /// The mean current since the last step, or `None` without a valid
    /// measurement.
    current: Option<Milliamperes>,
    /// The charge counter, when it is time to send it.
    charge: Option<StringCharge>,
}

impl CurrentMeter {
    const fn new(now: Instant) -> Self {
        Self {
            correction: CurrentCorrection::new(),
            counter: ChargeCounter::new(),
            send: Timeout::started(now, Duration::from_millis(STRING_CHARGE_PERIOD_MS)),
        }
    }

    /// Takes the currents since the last step. `open` says that every output
    /// has been open since then. The two packs are in series, so no current
    /// flows when those of this one are open. Every current is corrected
    /// here, before anything uses it.
    fn step(&mut self, now: Instant, inputs: &Inputs, open: bool, gain: Fraction) -> MeterReading {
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

        MeterReading {
            current: sum
                .checked_div(count)
                .and_then(|mean| i32::try_from(mean).ok())
                .map(Milliamperes::new),
            charge: self.send.is_expired(now).then(|| {
                self.send.restart(now);
                self.counter.reading()
            }),
        }
    }
}

/// The application of one BMS controller. A new one is made at every wake.
#[derive(Debug, Clone)]
pub struct BmsController {
    contactors: ContactorControl,
    contacts: ContactCheck,
    output_lead: OutputLead,
    stack: StackCheck,
    /// `None` in the rear BMS.
    meter: Option<CurrentMeter>,
    measurements: Measurements,
    limits: CurrentLimits,
    receiver: ChargeReceiver,
    charge: Option<ChargeUpdate>,
}

impl BmsController {
    /// The application of `bms` as it wakes at `now`. `output_lead` comes
    /// from the FRAM, and is `None` without a valid copy there.
    pub const fn new(now: Instant, bms: Bms, output_lead: Option<LeadState>) -> Self {
        Self {
            contactors: ContactorControl::new(now, bms),
            contacts: ContactCheck::new(now),
            output_lead: OutputLead::new(output_lead),
            stack: StackCheck::new(),
            meter: match bms {
                Bms::Front => Some(CurrentMeter::new(now)),
                Bms::Rear => None,
            },
            measurements: Measurements::new(),
            limits: CurrentLimits::new(now),
            receiver: ChargeReceiver::new(),
            charge: None,
        }
    }

    /// The measurements with their ages.
    pub const fn measurements(&self) -> &Measurements {
        &self.measurements
    }

    /// What the last step learned about the charge out of the battery.
    /// `None` when it had no new reading.
    pub const fn charge(&self) -> Option<ChargeUpdate> {
        self.charge
    }
}

impl Application for BmsController {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = Config;

    /// Runs one step at `now`, every 10 ms. The `config` has passed
    /// [`Config::check`].
    fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs {
        // As the last step left them, which is how they were while the
        // inputs were measured.
        let before = self.contactors.outputs();
        // Without safe power the contactors release, but then this step also
        // opens the outputs, long before a lead counts as broken.
        let voltages = self
            .output_lead
            .update(now, before.is_closed(), inputs.voltages);

        // The front BMS takes its own reading when it sends it, so both
        // controllers estimate from the same numbers.
        let (reading, string_charge, current) = match &mut self.meter {
            Some(meter) => {
                let reading = meter.step(now, inputs, before.is_open(), config.current_gain);
                self.measurements.update_current(now, reading.current);
                (reading.charge, reading.charge, reading.current)
            }
            None => {
                if let Some(current) = inputs.received.string_current {
                    self.measurements.receive_current(now, current);
                }
                (inputs.received.string_charge, None, None)
            }
        };
        // After the current, which the readings of the cells are paired with.
        self.measurements.update_boards(now, &inputs.boards);
        self.charge = reading.and_then(|reading| self.receiver.receive(now, reading));

        let conditions = Conditions {
            safe_power: inputs.safe_power,
            measurements: self.measurements.freshness(now),
            voltages,
            // Nothing checks the limits of the cells and the current yet.
            trip: None,
        };
        let contactors = self
            .contactors
            .step(now, inputs.received.contactor_command, conditions);

        // Both limits are zero while the BMS keeps its contactors open.
        let sample = match self.contactors.state() {
            BmsState::Following => self.measurements.sample(now),
            BmsState::Blocked(_) | BmsState::Tripped(_) => Measured::Invalid,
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
        let cells = self.measurements.cell_sum(now);

        Outputs {
            contactors,
            status: BmsStatus {
                state: self.contactors.state(),
                contactors,
                safe_power: inputs.safe_power,
                stack_voltage_fault: self.stack.update(now, voltages.stack, cells),
                contact_mismatch: contacts.mismatch,
                discharge_limit: self.limits.discharge().into(),
                charge_limit: self.limits.charge().into(),
                ..BmsStatus::default()
            },
            measurements: BmsMeasurements {
                stack: voltages.stack.map(Into::into),
                output: voltages.output.map(Into::into),
                current: current.map(Into::into),
            },
            read_contacts: contacts.read,
            output_lead: self.output_lead.state(),
            string_charge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auxiliary::MainContacts;
    use crate::current::RawCurrent;
    use crate::inputs::{
        BOARDS, BoardReading, CELLS_PER_BOARD, CellReading, PackVoltages, Received,
        SENSORS_PER_BOARD,
    };
    use crate::measurements::Freshness;
    use can2::{
        AliveCounter, BlockReason, CellVoltage, Celsius, ContactorCommand, Contactors,
        CurrentLimit, Numbered, RearContactors, StringCurrent,
    };
    use ecu_core::Millivolts;

    const CLOSED: Contactors = Contactors {
        negative: true,
        positive: true,
        precharge: false,
    };

    const INTACT: Option<LeadState> = Some(LeadState::Intact);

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
                ..Received::default()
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
        /// The charge that each has counted, and the gaps it has seen.
        counted: [i32; 2],
        gaps: [u32; 2],
    }

    impl Bus {
        fn new() -> Self {
            Self {
                now: Instant::ZERO,
                config: Config::default(),
                front: BmsController::new(Instant::ZERO, Bms::Front, INTACT),
                rear: BmsController::new(Instant::ZERO, Bms::Rear, INTACT),
                outputs: [Outputs::default(); 2],
                counted: [0; 2],
                gaps: [0; 2],
            }
        }

        /// Commands every contactor open, and closed in the last of `steps`
        /// steps. `offset` is the current that the shunt reads meanwhile.
        fn close_after(&mut self, steps: u32, offset: i32) {
            self.run(steps - 1, inputs(Contactors::OPEN, offset), true);
            self.run(1, inputs(CLOSED, offset), true);
            assert_eq!(self.outputs.map(|outputs| outputs.contactors), [CLOSED; 2]);
        }

        /// The auxiliary contacts of contactors that work, if `outputs` asked
        /// for them.
        fn contacts(outputs: &Outputs) -> Option<MainContacts> {
            outputs.read_contacts.then(|| outputs.contactors.into())
        }

        /// Runs `steps` steps. `delivered` says whether the charge that the
        /// front BMS sends reaches the rear one.
        fn run(&mut self, steps: u32, front: Inputs, delivered: bool) {
            for _ in 0..steps {
                self.now = self.now + Duration::from_millis(10);
                let [front_before, rear_before] = self.outputs;
                let front = Inputs {
                    contacts: Self::contacts(&front_before),
                    ..front
                };
                let sent = step(&mut self.front, self.now, front, &self.config);
                let count = self.now.as_millis() / 10;
                let rear = Inputs {
                    currents: Inputs::default().currents,
                    contacts: Self::contacts(&rear_before),
                    received: Received {
                        string_charge: sent.string_charge.filter(|_| delivered),
                        string_current: Some(Numbered {
                            message: sent.measurements.current,
                            counter: AliveCounter::new(count as u8),
                        }),
                        ..front.received
                    },
                    ..front
                };
                let received = step(&mut self.rear, self.now, rear, &self.config);
                assert_eq!(received.string_charge, None);
                self.outputs = [sent, received];

                for (index, bms) in [&self.front, &self.rear].into_iter().enumerate() {
                    match bms.charge() {
                        Some(ChargeUpdate::Counted {
                            milliampere_seconds,
                            ..
                        }) => self.counted[index] += milliampere_seconds,
                        Some(ChargeUpdate::Gap { .. }) => self.gaps[index] += 1,
                        None => {}
                    }
                }
            }
        }
    }

    #[test]
    fn both_controllers_count_the_same_charge() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        // 80 A out for 10 s, then 30 A in for 5 s.
        bus.run(1_000, inputs(CLOSED, 80_000), true);
        bus.run(500, inputs(CLOSED, -30_000), true);

        assert_eq!(bus.counted, [650_000; 2]);
        assert_eq!(bus.gaps, [0; 2]);
    }

    #[test]
    fn the_offset_is_subtracted() {
        let mut bus = Bus::new();
        bus.close_after(50, 500);
        bus.run(1_000, inputs(CLOSED, 10_500), true);

        assert_eq!(bus.counted, [100_000; 2]);
    }

    #[test]
    fn the_counter_stands_still_while_the_contactors_are_open() {
        let mut bus = Bus::new();
        bus.run(1_000, inputs(Contactors::OPEN, 700), true);
        assert_eq!(bus.counted, [0; 2]);
    }

    /// The precharge current goes through the shunt too.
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
            bus.run(9, inputs(Contactors::OPEN, 0), true);
            bus.run(1, inputs(contactors, 0), true);
            bus.run(100, inputs(contactors, 5_000), true);

            assert_eq!(bus.counted, [5_000; 2], "{contactors:?}");
        }
    }

    #[test]
    fn a_message_that_is_lost_loses_no_charge() {
        let mut bus = Bus::new();
        bus.close_after(10, 0);
        bus.run(100, inputs(CLOSED, 200_000), false);
        bus.run(100, inputs(CLOSED, 200_000), true);

        assert_eq!(bus.counted, [400_000; 2]);
        assert_eq!(bus.gaps, [0; 2]);
    }

    #[test]
    fn a_restart_of_the_front_bms_is_a_gap_in_the_rear_one() {
        let mut bus = Bus::new();
        bus.close_after(10, 0);
        bus.run(1_000, inputs(CLOSED, 200_000), true);
        bus.front = BmsController::new(bus.now, Bms::Front, INTACT);
        bus.close_after(10, 0);
        assert_eq!(bus.gaps, [0, 1]);

        let [_, before] = bus.counted;
        bus.run(100, inputs(CLOSED, 100_000), true);
        assert_eq!(bus.counted[1] - before, 100_000);
        assert_eq!(bus.gaps, [0, 1]);
    }

    /// The contactors of the front pack stay open, although the VCM still
    /// commands them closed. They close again only from the start of a sequence.
    #[test]
    fn a_front_bms_that_resets_while_driving_closes_nothing() {
        let mut bus = Bus::new();
        bus.close_after(50, 0);
        bus.run(100, inputs(CLOSED, 100_000), true);

        bus.front = BmsController::new(bus.now, Bms::Front, INTACT);
        for _ in 0..200 {
            bus.run(1, inputs(CLOSED, 0), true);
            let [front, rear] = bus.outputs;
            assert_eq!(front.contactors, Contactors::OPEN);
            assert_eq!(front.status.contactors, Contactors::OPEN);
            assert_eq!(front.status.state, BmsState::Blocked(BlockReason::Started));
            assert_eq!(rear.contactors, CLOSED);
        }

        bus.run(1, inputs(Contactors::OPEN, 0), true);
        for outputs in bus.outputs {
            assert_eq!(outputs.contactors, Contactors::OPEN);
            assert_eq!(outputs.status.state, BmsState::Following);
        }
        bus.run(1, inputs(CLOSED, 0), true);
        assert_eq!(bus.outputs[0].contactors, CLOSED);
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
            ..BmsStatus::default()
        };
        let following = BmsStatus {
            state: BmsState::Following,
            safe_power: true,
            stack_voltage_fault: false,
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
        bus.run(10, empty(Contactors::OPEN), true);
        bus.run(1, empty(CLOSED), true);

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
        bus.run(1, inputs(Contactors::OPEN, 0), true);
        assert_eq!(mismatch(&bus), [true; 2]);
        bus.run(1, inputs(Contactors::OPEN, 0), true);
        assert_eq!(mismatch(&bus), [false; 2]);
        bus.run(20, inputs(CLOSED, 0), true);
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
                bus.run(1, inputs(contactors, 0), true);
                for outputs in bus.outputs {
                    assert!(!outputs.status.contact_mismatch);
                    assert!(!outputs.read_contacts);
                }
            }
        }
    }

    #[test]
    fn the_front_bms_sends_the_corrected_current_and_both_the_voltages() {
        let mut bus = Bus::new();
        bus.config.current_gain = Fraction::from_percent(105);
        bus.close_after(50, 0);
        bus.run(1, inputs(CLOSED, 100_000), true);

        let voltage = Some(Millivolts::new(177_600).into());
        let [front, rear] = bus.outputs.map(|outputs| outputs.measurements);
        let expected = BmsMeasurements {
            stack: voltage,
            output: voltage,
            current: StringCurrent::from_deciamperes(1_050),
        };
        assert_eq!(front, expected);
        assert_eq!(
            rear,
            BmsMeasurements {
                current: None,
                ..expected
            }
        );
        assert_eq!(
            bus.rear.measurements().current(bus.now),
            Measured::Valid(Milliamperes::new(105_000))
        );
    }

    /// An old current would look new to the rear BMS.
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
        bus.run(1_000, inputs(CLOSED, 50_000), true);
        let limits = |bus: &Bus| {
            bus.outputs.map(|outputs| {
                let status = outputs.status;
                [status.discharge_limit, status.charge_limit].map(CurrentLimit::as_deciamperes)
            })
        };
        assert_eq!(limits(&bus), [[2_500, 1_000]; 2]);

        let mut lost = inputs(CLOSED, 50_000);
        lost.received.contactor_command = None;
        bus.run(9, lost, true);
        assert_eq!(limits(&bus), [[2_500, 1_000]; 2]);
        bus.run(1, lost, true);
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
        bus.run(1_000, inputs(CLOSED, 0), true);
        let silent = Inputs {
            boards: Inputs::default().boards,
            ..inputs(CLOSED, 0)
        };
        for (steps, expected) in [(24, 2_500), (1, 2_450), (24, 1_250), (1, 0)] {
            bus.run(steps, silent, true);
            for outputs in bus.outputs {
                let limit = outputs.status.discharge_limit;
                assert_eq!(limit.as_deciamperes(), expected);
            }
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
        bus.run(15, broken(CLOSED), true);
        assert_eq!(bus.outputs[0].output_lead, INTACT);
        bus.run(1, broken(CLOSED), true);

        let [front, _] = bus.outputs;
        assert_eq!(front.output_lead, Some(LeadState::Broken));
        assert_eq!(front.measurements.output, None);
        // The VCM opens the contactors, not the BMS.
        assert_eq!(front.contactors, CLOSED);

        bus.front = BmsController::new(bus.now, Bms::Front, front.output_lead);
        bus.run(10, inputs(Contactors::OPEN, 0), true);
        assert_eq!(bus.outputs[0].measurements.output, None);
        bus.run(1, inputs(CLOSED, 0), true);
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
        bus.run(50, inputs(CLOSED, 0), true);
        let released = Inputs {
            safe_power: false,
            voltages: PackVoltages {
                output: Some(Millivolts::ZERO),
                ..inputs(CLOSED, 0).voltages
            },
            ..inputs(CLOSED, 0)
        };
        bus.run(100, released, true);

        for outputs in bus.outputs {
            assert_eq!(outputs.output_lead, INTACT);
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
            bus.run(steps, inputs, true);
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
        let command = can2::Message::ContactorCommand(ContactorCommand::default());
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
            if let Ok((message, counter)) = can2::Message::decode(can2::CONTACTOR_COMMAND_ID, &data)
            {
                inputs.received.receive_can2(message, counter);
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
        bus.run(100, half, true);

        assert_eq!(bus.counted, [50_000; 2]);
    }

    #[test]
    fn a_late_step_takes_every_current() {
        let mut late = inputs(CLOSED, 100_000);
        late.currents.fill(Some(raw(100_000)));
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let closed = inputs(CLOSED, 0);
        let [_, _, first, second, third] = [
            (0, inputs(Contactors::OPEN, 0)),
            (10, closed),
            (90, closed),
            (110, late),
            (210, closed),
        ]
        .map(|(millis, inputs)| {
            let now = Instant::from_millis(millis);
            step(&mut front, now, inputs, &Config::default())
        });

        let expected = Some(StringCharge::from_milliampere_seconds(2_000));
        assert_eq!(first.string_charge, None);
        assert_eq!(second.string_charge, expected);
        assert_eq!(third.string_charge, expected);
    }

    #[test]
    fn the_front_bms_sends_at_the_period() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let sent: Vec<u32> = (1..=50)
            .map(|step| step * 10)
            .filter(|millis| {
                front
                    .step(
                        Instant::from_millis(*millis),
                        &inputs(CLOSED, 0),
                        &Config::default(),
                    )
                    .string_charge
                    .is_some()
            })
            .collect();

        assert_eq!(sent, [100, 200, 300, 400, 500]);
    }

    /// Another node cannot replace the front BMS's own measurement.
    #[test]
    fn the_front_bms_ignores_a_received_reading() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        let mut inputs = inputs(CLOSED, 0);
        inputs.received.string_charge = Some(StringCharge::from_milliampere_seconds(77));
        front.step(Instant::from_millis(10), &inputs, &Config::default());

        assert_eq!(front.charge(), None);
    }

    /// The rear BMS has no shunt, so currents in its inputs mean nothing.
    #[test]
    fn the_rear_bms_sends_nothing() {
        let mut rear = BmsController::new(Instant::ZERO, Bms::Rear, INTACT);
        for step in 1..=50 {
            let outputs = rear.step(
                Instant::from_millis(step * 10),
                &inputs(CLOSED, 50_000),
                &Config::default(),
            );
            assert_eq!(outputs.string_charge, None);
            assert_eq!(rear.charge(), None);
        }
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
            bus.run(360_000, inputs(CLOSED, 100_007), true);

            assert_eq!(bus.counted, [expected; 2]);
            assert_eq!(bus.gaps, [0; 2]);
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

    #[test]
    fn the_front_bms_loses_the_current_without_a_measurement() {
        let mut front = BmsController::new(Instant::ZERO, Bms::Front, INTACT);
        front.step(Instant::ZERO, &inputs(CLOSED, 50_000), &Config::default());
        for step in 1..=50 {
            let now = Instant::from_millis(step * 10);
            // The message of another node cannot replace the shunt.
            let mut inputs = Inputs::default();
            inputs.received.string_current = Some(Numbered {
                message: Some(StringCurrent::ZERO),
                counter: AliveCounter::new(step as u8),
            });
            front.step(now, &inputs, &Config::default());
        }

        assert_eq!(
            front.measurements().current(Instant::from_millis(500)),
            Measured::Invalid
        );
    }

    #[test]
    fn the_rear_bms_is_valid_with_every_board_and_the_received_current() {
        let mut rear = BmsController::new(Instant::ZERO, Bms::Rear, INTACT);
        let now = Instant::from_millis(10);
        let mut inputs = Inputs {
            // It has no shunt, so these mean nothing.
            ..inputs(CLOSED, 50_000)
        };
        rear.step(now, &inputs, &Config::default());
        assert_eq!(rear.measurements().freshness(now), Freshness::Invalid);

        inputs.received.string_current = Some(Numbered {
            message: StringCurrent::from_deciamperes(-120),
            counter: AliveCounter::new(0),
        });
        rear.step(now, &inputs, &Config::default());
        assert_eq!(rear.measurements().freshness(now), Freshness::Valid);
        assert_eq!(
            rear.measurements().current(now),
            Measured::Valid(Milliamperes::new(-12_000))
        );
    }
}
