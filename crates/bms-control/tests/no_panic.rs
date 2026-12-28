//! The step function does not panic, whatever it is given.

use bms_control::config::CURRENT_GAIN;
use bms_control::current::RawCurrent;
use bms_control::inputs::{BoardReading, MAX_CURRENTS, Received};
use bms_control::{BmsController, Config, Inputs};
use can2::{
    AliveCounter, Bms, CellVoltage, Celsius, Contactors, Numbered, StringCharge, StringCurrent,
};
use ecu_core::{Application, Fraction, Instant, Milliamperes};
use proptest::prelude::*;

fn board() -> impl Strategy<Value = BoardReading> {
    // A group with an unknown value is not a reading.
    let cells = any::<[u16; 8]>().prop_map(|cells| {
        let cells = cells.map(CellVoltage::from_millivolts);
        cells
            .iter()
            .all(Option::is_some)
            .then(|| cells.map(Option::unwrap_or_default))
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

fn string_current() -> impl Strategy<Value = Option<Numbered<Option<StringCurrent>>>> {
    let numbered = (any::<i16>(), any::<u8>()).prop_map(|(current, count)| Numbered {
        message: StringCurrent::from_deciamperes(current),
        counter: AliveCounter::new(count),
    });
    proptest::option::of(numbered)
}

fn config() -> impl Strategy<Value = Config> {
    let bounds =
        CURRENT_GAIN.min.as_hundredths_of_percent()..=CURRENT_GAIN.max.as_hundredths_of_percent();
    bounds.prop_map(|gain| Config {
        current_gain: Fraction::from_hundredths_of_percent(gain),
    })
}

fn inputs() -> impl Strategy<Value = Inputs> {
    let current = prop_oneof![
        Just(None),
        Just(Some(i32::MIN)),
        Just(Some(i32::MAX)),
        any::<i32>().prop_map(Some),
    ];
    let currents = proptest::collection::vec(current, MAX_CURRENTS);
    let string_charge = proptest::option::of(any::<i32>());

    let boards = proptest::array::uniform6(board());
    (
        currents,
        any::<[bool; 3]>(),
        boards,
        string_charge,
        string_current(),
    )
        .prop_map(
            |(currents, [negative, positive, precharge], boards, string_charge, string_current)| {
                let mut inputs = Inputs {
                    contactors: Contactors {
                        negative,
                        positive,
                        precharge,
                    },
                    boards,
                    received: Received {
                        string_charge: string_charge.map(StringCharge::from_milliampere_seconds),
                        string_current,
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

fn bms() -> impl Strategy<Value = Bms> {
    prop_oneof![Just(Bms::Front), Just(Bms::Rear)]
}

proptest! {
    /// Arbitrary inputs at arbitrary times, the clock's wrap included.
    #[test]
    fn step_does_not_panic(
        bms in bms(),
        config in config(),
        wake in any::<u32>(),
        steps in proptest::collection::vec((any::<u32>(), inputs()), 1..50),
    ) {
        let mut controller = BmsController::new(Instant::from_millis(wake), bms);
        for (now, inputs) in steps {
            let now = Instant::from_millis(now);
            controller.step(now, &inputs, &config);
            controller.measurements().freshness(now);
        }
    }

    /// Arbitrary currents at the 10 ms period, across the wrap of the clock.
    /// The contactors stay open for the whole run, so that the offset is
    /// measured too.
    #[test]
    fn step_does_not_panic_at_its_period(
        bms in bms(),
        config in config(),
        wake in (u32::MAX - 1_000)..=u32::MAX,
        open in any::<bool>(),
        inputs in proptest::collection::vec(inputs(), 1..100),
    ) {
        let mut controller = BmsController::new(Instant::from_millis(wake), bms);
        for (step, mut inputs) in (0u32..).zip(inputs) {
            if open {
                inputs.contactors = Contactors::default();
            }
            let now = Instant::from_millis(wake.wrapping_add(step * 10));
            controller.step(now, &inputs, &config);
        }
    }
}
