//! The step function does not panic, whatever it is given.

use aphid_can::{
    AliveCounter, Bms, BmsState, CellVoltage, Celsius, ContactorCommand, Contactors, CurrentLimit,
    Numbered, RearContactors,
};
use bms_control::auxiliary::MainContacts;
use bms_control::balancing::BalancingConfig;
use bms_control::config::CURRENT_GAIN;
use bms_control::contactors::MAX_CLOSING_DIFFERENCE;
use bms_control::current::RawCurrent;
use bms_control::inputs::{
    BoardReading, CellReading, MAX_CURRENTS, PackVoltages, PerCell, Received, Stored,
};
use bms_control::limits::LimitConfig;
use bms_control::protection::{ProtectionConfig, TRIP_CURRENT};
use bms_control::state_of_charge::{CellEstimate, ChargeConfig, ChargeEstimate};
use bms_control::voltages::LeadState;
use bms_control::{BmsController, Config, Inputs, Outputs};
use ecu_core::{Application, Fraction, Instant, Milliamperes, Millivolts, SleepStatus};
use proptest::prelude::*;

fn board() -> impl Strategy<Value = BoardReading> {
    // A group with an unknown value is not a reading.
    let cells = (any::<u32>(), any::<[u16; 8]>()).prop_map(|(converted, cells)| {
        let cells = cells.map(CellVoltage::from_millivolts);
        cells.iter().all(Option::is_some).then(|| CellReading {
            converted: Instant::from_millis(converted),
            voltages: cells.map(Option::unwrap_or_default),
        })
    });
    let temperatures = any::<[i8; 2]>().prop_map(|sensors| {
        let sensors = sensors.map(Celsius::from_degrees);
        sensors
            .iter()
            .all(Option::is_some)
            .then(|| sensors.map(Option::unwrap_or_default))
    });

    (cells, temperatures, any::<[bool; 2]>()).prop_map(
        |(cells, temperatures, [has_cells, has_temperatures])| BoardReading {
            cells: cells.filter(|_| has_cells),
            temperatures: temperatures.filter(|_| has_temperatures),
        },
    )
}

/// Any voltages, and often two that are close to each other.
fn voltages() -> impl Strategy<Value = PackVoltages> {
    let any_voltage = || proptest::option::of(any::<u32>());
    prop_oneof![
        (any_voltage(), any_voltage()),
        (170_000..190_000u32, 170_000..190_000u32)
            .prop_map(|(stack, output)| (Some(stack), Some(output))),
    ]
    .prop_map(|(stack, output)| PackVoltages {
        stack: stack.map(Millivolts::new),
        output: output.map(Millivolts::new),
    })
}

fn contacts() -> impl Strategy<Value = Option<MainContacts>> {
    proptest::option::of(
        any::<[bool; 2]>().prop_map(|[negative, positive]| MainContacts { negative, positive }),
    )
}

fn stored() -> impl Strategy<Value = Stored> {
    let output_lead = prop_oneof![
        Just(None),
        Just(Some(LeadState::Broken)),
        Just(Some(LeadState::Intact)),
    ];
    let cell = (0.0..=1.0f32, 0.0..=1.0f32)
        .prop_map(|(charge, variance)| CellEstimate::new(charge, variance).unwrap());
    let cells = proptest::array::uniform6(proptest::array::uniform8(cell));
    let charge =
        (cells, -10.0..=10.0f32).prop_map(|(cells, slow)| ChargeEstimate::new(cells, slow));
    (output_lead, any::<bool>(), charge).prop_map(|(output_lead, valid, charge)| Stored {
        output_lead,
        charge: charge.filter(|_| valid),
    })
}

/// Often every output open, so that the BMS is released now and then.
fn contactor_command() -> impl Strategy<Value = Option<Numbered<ContactorCommand>>> {
    let bits = prop_oneof![Just([false; 5]), any::<[bool; 5]>()];
    let numbered = (bits, any::<bool>(), any::<u16>(), any::<u8>()).prop_map(
        |(
            [negative, positive, precharge, rear_negative, rear_positive],
            fault_clear,
            target,
            count,
        )| {
            Numbered {
                message: ContactorCommand {
                    front: Contactors {
                        negative,
                        positive,
                        precharge,
                    },
                    rear: RearContactors {
                        negative: rear_negative,
                        positive: rear_positive,
                    },
                    fault_clear,
                    balance_to: CellVoltage::from_millivolts(target),
                },
                counter: AliveCounter::new(count),
            }
        },
    );
    proptest::option::of(numbered)
}

fn config() -> impl Strategy<Value = Config> {
    let bounds =
        CURRENT_GAIN.min.as_hundredths_of_percent()..=CURRENT_GAIN.max.as_hundredths_of_percent();
    let maxima = (0..=250_000i32, 0..=100_000i32);
    let trip = TRIP_CURRENT.min.get()..=TRIP_CURRENT.max.get();
    (bounds, any::<bool>(), maxima, trip).prop_map(
        |(gain, auxiliary_contacts, (discharge, charge), trip)| {
            let config = Config {
                current_gain: Fraction::from_hundredths_of_percent(gain),
                auxiliary_contacts,
                limits: LimitConfig {
                    discharge_maximum: Milliamperes::new(discharge),
                    charge_maximum: Milliamperes::new(charge),
                    ..LimitConfig::default()
                },
                protection: ProtectionConfig {
                    trip_current: Milliamperes::new(trip),
                    ..ProtectionConfig::default()
                },
                charge: ChargeConfig::default(),
                balancing: BalancingConfig::default(),
            };
            assert_eq!(config.check(), Ok(()));
            config
        },
    )
}

fn inputs() -> impl Strategy<Value = Inputs> {
    let current = prop_oneof![
        Just(None),
        Just(Some(i32::MIN)),
        Just(Some(i32::MAX)),
        any::<i32>().prop_map(Some),
    ];
    let currents = proptest::collection::vec(current, MAX_CURRENTS);

    let boards = proptest::array::uniform6(board());
    (
        currents,
        (any::<bool>(), voltages(), contacts()),
        boards,
        (contactor_command(), any::<bool>(), any::<bool>()),
    )
        .prop_map(
            |(
                currents,
                (safe_power, voltages, contacts),
                boards,
                (contactor_command, reset_requested, keep_awake),
            )| {
                let mut inputs = Inputs {
                    voltages,
                    contacts,
                    safe_power,
                    boards,
                    received: Received {
                        contactor_command,
                        reset_requested,
                        keep_awake,
                    },
                    ..Inputs::default()
                };
                for (slot, current) in inputs.currents.iter_mut().zip(currents) {
                    *slot = current.map(|current| RawCurrent::new(Milliamperes::new(current)));
                }
                inputs
            },
        )
}

/// What holds after every step. `before` has the contactors from the step
/// before.
fn check(bms: Bms, before: Contactors, inputs: &Inputs, outputs: &Outputs, config: &Config) {
    assert_eq!(outputs.contactors, outputs.status.contactors);
    assert_eq!(
        outputs.reset,
        inputs.received.reset_requested && before.is_open()
    );
    if outputs.reset || outputs.sleep == SleepStatus::MaySleep {
        assert!(outputs.contactors.is_open());
    }
    if outputs.status.state != BmsState::Following {
        assert!(outputs.contactors.is_open());
        assert_eq!(outputs.balancing, PerCell::default());
    }
    if outputs.status.state != BmsState::Following || outputs.status.open_request.is_some() {
        assert_eq!(outputs.status.discharge_limit, CurrentLimit::ZERO);
        assert_eq!(outputs.status.charge_limit, CurrentLimit::ZERO);
    }
    let LimitConfig {
        discharge_maximum,
        charge_maximum,
        ..
    } = config.limits;
    assert!(outputs.status.discharge_limit <= discharge_maximum.into());
    assert!(outputs.status.charge_limit <= charge_maximum.into());
    if !outputs.status.safe_power {
        assert!(outputs.contactors.is_open());
    }
    if outputs.output_lead != Some(LeadState::Intact) {
        assert_eq!(outputs.measurements.output, None);
    }
    if bms == Bms::Rear {
        assert!(!outputs.contactors.precharge);
    } else if outputs.contactors.is_closed() && !before.is_closed() {
        let PackVoltages { stack, output } = inputs.voltages;
        let difference = stack.unwrap().abs_diff(output.unwrap());
        assert!(difference <= MAX_CLOSING_DIFFERENCE);
    }
}

/// Every value is a number from 0 to 1.
fn check_estimate(controller: &BmsController) {
    let cells = controller.estimate().map(ChargeEstimate::cells);
    for cell in cells.into_iter().flatten().flatten() {
        assert!(CellEstimate::new(cell.charge(), cell.variance()).is_some());
    }
}

fn bms() -> impl Strategy<Value = Bms> {
    prop_oneof![Just(Bms::Front), Just(Bms::Rear)]
}

proptest! {
    /// Arbitrary inputs at arbitrary times, the clock's wrap included.
    #[test]
    fn step_does_not_panic(
        bms in bms(),
        stored in stored(),
        config in config(),
        wake in any::<u32>(),
        steps in proptest::collection::vec((any::<u32>(), inputs()), 1..50),
    ) {
        let mut controller = BmsController::new(Instant::from_millis(wake), bms, stored);
        let mut before = Contactors::OPEN;
        for (now, inputs) in steps {
            let now = Instant::from_millis(now);
            let outputs = controller.step(now, &inputs, &config);
            check(bms, before, &inputs, &outputs, &config);
            before = outputs.contactors;
            controller.measurements().freshness(now);
            check_estimate(&controller);
        }
    }

    /// Arbitrary inputs at the 10 ms period, across the wrap of the clock.
    /// In some runs every contactor stays open, so that the offset is
    /// measured, and in some every measurement is there, so that the BMS
    /// follows the commands.
    #[test]
    fn step_does_not_panic_at_its_period(
        bms in bms(),
        stored in stored(),
        config in config(),
        wake in (u32::MAX - 1_000)..=u32::MAX,
        open in any::<bool>(),
        measured in any::<bool>(),
        inputs in proptest::collection::vec(inputs(), 1..100),
    ) {
        let mut controller = BmsController::new(Instant::from_millis(wake), bms, stored);
        let mut before = Contactors::OPEN;
        for (step, mut inputs) in (0u32..).zip(inputs) {
            if open {
                inputs.received.contactor_command = None;
            }
            if measured {
                inputs.boards = [BoardReading {
                    cells: Some(CellReading {
                        converted: Instant::from_millis(wake.wrapping_add(step * 10)),
                        voltages: [CellVoltage::from_millivolts(3_700).unwrap(); 8],
                    }),
                    temperatures: Some([Celsius::default(); 2]),
                }; 6];
                inputs.currents[0] = Some(RawCurrent::default());
            }
            let now = Instant::from_millis(wake.wrapping_add(step * 10));
            let outputs = controller.step(now, &inputs, &config);
            check(bms, before, &inputs, &outputs, &config);
            before = outputs.contactors;
            check_estimate(&controller);
        }
    }
}
