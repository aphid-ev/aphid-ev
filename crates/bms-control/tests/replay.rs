//! A recorded drive is the parameters and a list of inputs with their times,
//! serialised with serde. Replaying it gives the same outputs and charge as the drive did.

use bms_control::charge::ChargeUpdate;
use bms_control::current::RawCurrent;
use bms_control::{BmsController, Config, Inputs, Outputs};
use can2::{Bms, Contactors, StringCharge};
use ecu_core::{Application, Fraction, Instant, Milliamperes};

/// A short drive: the offset is measured, then a current that changes. The
/// front BMS uses the currents and the rear BMS the message.
fn drive() -> Vec<(Instant, Inputs)> {
    (0..200i32)
        .map(|step| {
            let mut inputs = Inputs::default();
            let closed = step >= 50;
            inputs.contactors = Contactors {
                negative: closed,
                positive: closed,
                precharge: false,
            };
            let current = if closed { 300 + step * 1_000 } else { 300 };
            inputs.currents[..10].fill(Some(RawCurrent::new(Milliamperes::new(current))));
            inputs.received.string_charge =
                (step % 10 == 0).then(|| StringCharge::from_milliampere_seconds(step * 500));
            (Instant::from_millis(step.unsigned_abs() * 10), inputs)
        })
        .collect()
}

type Step = (Outputs, Option<ChargeUpdate>);

fn run(bms: Bms, config: &Config, drive: &[(Instant, Inputs)]) -> Vec<Step> {
    let mut controller = BmsController::new(Instant::ZERO, bms);
    drive
        .iter()
        .map(|(now, inputs)| {
            let outputs = controller.step(*now, inputs, config);
            (outputs, controller.charge())
        })
        .collect()
}

#[test]
fn a_recorded_drive_replays_the_same() {
    let recorded = (
        Config {
            current_gain: Fraction::from_percent(103),
        },
        drive(),
    );
    let bytes = postcard::to_allocvec(&recorded).unwrap();
    let replayed: (Config, Vec<(Instant, Inputs)>) = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(replayed, recorded);

    for bms in [Bms::Front, Bms::Rear] {
        let results = run(bms, &recorded.0, &recorded.1);
        assert_eq!(run(bms, &replayed.0, &replayed.1), results);
        assert!(results.iter().any(|(_, charge)| charge.is_some()));
    }
}

#[test]
fn outputs_serialise() {
    let outputs: Vec<Outputs> = run(Bms::Front, &Config::default(), &drive())
        .into_iter()
        .map(|(outputs, _)| outputs)
        .collect();
    let bytes = postcard::to_allocvec(&outputs).unwrap();
    let decoded: Vec<Outputs> = postcard::from_bytes(&bytes).unwrap();

    assert_eq!(decoded, outputs);
}
