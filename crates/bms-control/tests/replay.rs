//! A recorded drive is the parameters and a list of inputs with their times,
//! serialised with serde. Replaying it gives the same outputs and charge as the drive did.

use bms_control::auxiliary::MainContacts;
use bms_control::charge::ChargeUpdate;
use bms_control::current::RawCurrent;
use bms_control::inputs::{BOARDS, BoardReading, CellReading, PackVoltages};
use bms_control::measurements::Freshness;
use bms_control::voltages::LeadState;
use bms_control::{BmsController, Config, Inputs, Outputs};
use can2::{
    AliveCounter, Bms, BmsState, CellVoltage, Celsius, ContactorCommand, Contactors, CurrentLimit,
    Numbered, RearContactors, StringCharge, StringCurrent,
};
use ecu_core::{Application, Fraction, Instant, Milliamperes, Millivolts};

/// A short drive: the offset is measured, then a current that changes. The
/// front BMS uses the currents and the rear BMS the messages. The cell
/// boards answer every 100 ms.
fn drive() -> Vec<(Instant, Inputs)> {
    (0..200i32)
        .map(|step| {
            let mut inputs = Inputs::default();
            let closed = step >= 50;
            inputs.voltages = PackVoltages {
                stack: Some(Millivolts::new(177_600)),
                output: Some(Millivolts::new(177_000)),
            };
            inputs.contacts = Some(MainContacts {
                negative: closed,
                positive: closed,
            });
            inputs.safe_power = closed;
            inputs.received.contactor_command = Some(Numbered {
                message: ContactorCommand {
                    front: Contactors {
                        negative: closed,
                        positive: closed,
                        precharge: false,
                    },
                    rear: RearContactors {
                        negative: closed,
                        positive: closed,
                    },
                    ..ContactorCommand::default()
                },
                counter: AliveCounter::new(step as u8),
            });
            let current = if closed { 300 + step * 1_000 } else { 300 };
            inputs.currents[..10].fill(Some(RawCurrent::new(Milliamperes::new(current))));
            inputs.received.string_current = Some(Numbered {
                message: StringCurrent::from_deciamperes((current / 100) as i16),
                counter: AliveCounter::new(step as u8),
            });
            if step % 10 == 0 {
                inputs.boards = [BoardReading {
                    cells: Some(CellReading {
                        // One step before, when the rear BMS knows the current too.
                        converted: Instant::from_millis(
                            (step.unsigned_abs() * 10).saturating_sub(10),
                        ),
                        voltages: [CellVoltage::from_millivolts(3_700).unwrap(); 8],
                    }),
                    temperatures: Some([Celsius::from_degrees(20).unwrap(); 2]),
                }; BOARDS];
            }
            inputs.received.string_charge =
                (step % 10 == 0).then(|| StringCharge::from_milliampere_seconds(step * 500));
            (Instant::from_millis(step.unsigned_abs() * 10), inputs)
        })
        .collect()
}

type Step = (Outputs, Option<ChargeUpdate>, Freshness);

fn run(bms: Bms, config: &Config, drive: &[(Instant, Inputs)]) -> Vec<Step> {
    let mut controller = BmsController::new(Instant::ZERO, bms, Some(LeadState::Intact));
    drive
        .iter()
        .map(|(now, inputs)| {
            let outputs = controller.step(*now, inputs, config);
            let freshness = controller.measurements().freshness(*now);
            (outputs, controller.charge(), freshness)
        })
        .collect()
}

#[test]
fn a_recorded_drive_replays_the_same() {
    let recorded = (
        Config {
            current_gain: Fraction::from_percent(103),
            ..Config::default()
        },
        drive(),
    );
    let bytes = postcard::to_allocvec(&recorded).unwrap();
    let replayed: (Config, Vec<(Instant, Inputs)>) = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(replayed, recorded);

    for bms in [Bms::Front, Bms::Rear] {
        let results = run(bms, &recorded.0, &recorded.1);
        assert_eq!(run(bms, &replayed.0, &replayed.1), results);
        assert!(results.iter().any(|(_, charge, _)| charge.is_some()));
        assert!(
            results
                .iter()
                .any(|(outputs, ..)| outputs.status.discharge_limit > CurrentLimit::ZERO)
        );
        assert!(
            results
                .iter()
                .all(|(_, _, freshness)| *freshness == Freshness::Valid)
        );
        assert!(
            results
                .iter()
                .all(|(outputs, ..)| outputs.status.state == BmsState::Following)
        );
    }
}

#[test]
fn outputs_serialise() {
    let outputs: Vec<Outputs> = run(Bms::Front, &Config::default(), &drive())
        .into_iter()
        .map(|(outputs, ..)| outputs)
        .collect();
    let bytes = postcard::to_allocvec(&outputs).unwrap();
    let decoded: Vec<Outputs> = postcard::from_bytes(&bytes).unwrap();

    assert_eq!(decoded, outputs);
}
