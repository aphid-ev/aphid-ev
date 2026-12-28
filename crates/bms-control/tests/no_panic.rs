//! The step function does not panic, whatever it is given.

use bms_control::inputs::{MAX_CURRENTS, Received};
use bms_control::{BmsController, Inputs};
use can2::{Bms, Contactors, StringCharge};
use ecu_core::{Application, Instant, Milliamperes};
use proptest::prelude::*;

fn inputs() -> impl Strategy<Value = Inputs> {
    let current = prop_oneof![
        Just(None),
        Just(Some(i32::MIN)),
        Just(Some(i32::MAX)),
        any::<i32>().prop_map(Some),
    ];
    let currents = proptest::collection::vec(current, MAX_CURRENTS);
    let string_charge = proptest::option::of(any::<i32>());

    (currents, any::<[bool; 3]>(), string_charge).prop_map(
        |(currents, [negative, positive, precharge], string_charge)| {
            let mut inputs = Inputs {
                contactors: Contactors {
                    negative,
                    positive,
                    precharge,
                },
                received: Received {
                    string_charge: string_charge.map(StringCharge::from_milliampere_seconds),
                },
                ..Inputs::default()
            };
            for (slot, current) in inputs.currents.iter_mut().zip(currents) {
                *slot = current.map(Milliamperes::new);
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
        wake in any::<u32>(),
        steps in proptest::collection::vec((any::<u32>(), inputs()), 1..50),
    ) {
        let mut controller = BmsController::new(Instant::from_millis(wake), bms);
        for (now, inputs) in steps {
            controller.step(Instant::from_millis(now), &inputs, &());
        }
    }

    /// Arbitrary currents at the 10 ms period, across the wrap of the clock.
    /// The contactors stay open for the whole run, so that the offset is
    /// measured too.
    #[test]
    fn step_does_not_panic_at_its_period(
        bms in bms(),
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
            controller.step(now, &inputs, &());
        }
    }
}
