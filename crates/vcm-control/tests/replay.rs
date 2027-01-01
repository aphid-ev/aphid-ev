//! A recorded drive is a list of inputs with their times, serialised with
//! serde. Replaying it gives the same outputs and faults as the drive did.

use aphid_can::{AliveCounter, BmsMeasurements, BmsStatus, Numbered};
use ecu_core::{Application, Instant, Millivolts};
use ev_can::InverterStatus;
use vcm_control::inputs::{Received, ReceivedBms};
use vcm_control::service::ServiceFrames;
use vcm_control::{Config, Inputs, Outputs, Vcm};

/// A short drive: everything healthy, then the interlock opens.
fn drive() -> Vec<(Instant, Inputs)> {
    (0..50u32)
        .map(|step| {
            let counter = AliveCounter::new(step as u8);
            let bms = ReceivedBms {
                status: Some(Numbered {
                    message: BmsStatus::default(),
                    counter,
                }),
                measurements: Some(Numbered {
                    message: BmsMeasurements::default(),
                    counter,
                }),
            };
            let mut inputs = Inputs::default();
            inputs.switches.ign = true;
            inputs.switches.interlock = step < 40;
            inputs.switches.d2 = true;
            inputs.switches.r2 = true;
            inputs.analog.accel1 = Millivolts::new(300 + step);
            inputs.analog.accel2 = Millivolts::new(2_700 - step);
            inputs.analog.accel_supply = Millivolts::new(2_500);
            inputs.analog.pp = Millivolts::new(3_000);
            inputs.received = Received {
                inverter_status: Some(InverterStatus::default()),
                front_bms: bms,
                rear_bms: bms,
                supervisor: None,
                reset_requested: false,
                service: ServiceFrames::default(),
            };
            (Instant::from_millis(step * 10), inputs)
        })
        .collect()
}

fn run(drive: &[(Instant, Inputs)]) -> (Vec<Outputs>, Vcm) {
    let mut vcm = Vcm::new(Instant::ZERO);
    let outputs = drive
        .iter()
        .map(|(now, inputs)| vcm.step(*now, inputs, &Config::default()))
        .collect();
    (outputs, vcm)
}

#[test]
fn a_recorded_drive_replays_the_same() {
    let recorded = drive();
    let bytes = postcard::to_allocvec(&recorded).unwrap();
    let replayed: Vec<(Instant, Inputs)> = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(replayed, recorded);

    let (outputs, vcm) = run(&recorded);
    let (replayed_outputs, replayed_vcm) = run(&replayed);
    assert_eq!(replayed_outputs, outputs);
    assert_eq!(replayed_vcm.faults(), vcm.faults());
    assert!(!vcm.faults().is_empty());
}

#[test]
fn outputs_serialise() {
    let (outputs, _) = run(&drive());
    let bytes = postcard::to_allocvec(&outputs).unwrap();
    let decoded: Vec<Outputs> = postcard::from_bytes(&bytes).unwrap();

    assert_eq!(decoded, outputs);
}
