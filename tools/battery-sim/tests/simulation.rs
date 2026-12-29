//! Both BMS applications on the simulated battery.

use battery_sim::pack::CELLS;
use battery_sim::{
    ChannelError, Errors, Fault, Profile, Report, Scenario, Simulation, Spread, TimedFault,
};
use bms_control::measurements::Freshness;
use can2::{BlockReason, Bms, BmsState, OpenReason, TripReason};

const BOTH: [Bms; 2] = [Bms::Front, Bms::Rear];

fn with_errors(errors: Errors) -> Simulation {
    Simulation::new(Scenario {
        errors,
        ..Scenario::default()
    })
}

fn fault(fault: Fault, from: f64, to: f64) -> Errors {
    Errors {
        faults: vec![TimedFault { fault, from, to }],
        ..Errors::default()
    }
}

fn state(simulation: &Simulation, bms: Bms) -> BmsState {
    simulation.controller(bms).outputs().status.state
}

fn freshness(simulation: &Simulation, bms: Bms) -> Freshness {
    let (application, now) = simulation
        .controller(bms)
        .application(simulation.now())
        .unwrap();
    application.measurements().freshness(now)
}

/// The difference between what `bms` has counted and the true charge, as a
/// part of the true charge.
fn counting_error(simulation: &Simulation, bms: Bms) -> f64 {
    simulation.controller(bms).counted() / simulation.delivered() - 1.0
}

#[test]
fn the_contactors_close_after_a_precharge() {
    let mut simulation = Simulation::new(Scenario::default());
    for bms in BOTH {
        assert_eq!(
            simulation.controller(bms).outputs().contactors,
            Default::default()
        );
    }
    simulation.run(2);

    assert!(simulation.is_connected());
    for bms in BOTH {
        let status = simulation.controller(bms).outputs().status;
        assert_eq!(status.state, BmsState::Following, "{bms:?}");
        assert!(!status.stack_voltage_fault, "{bms:?}");
        assert!(!status.contact_mismatch, "{bms:?}");
    }
}

#[test]
fn both_controllers_count_the_charge_of_a_drive() {
    let mut simulation = Simulation::new(Scenario::default());
    let before = simulation.pack(Bms::Rear).cells()[0].clone();
    simulation.run(3_600);

    // About 32 A for an hour.
    let delivered = simulation.delivered() / 3_600.0;
    assert!((30.0..34.0).contains(&delivered), "{delivered} Ah");
    let after = &simulation.pack(Bms::Rear).cells()[0];
    let lost = (before.charge() - after.charge()) * after.capacity();
    assert!((lost / simulation.delivered() - 1.0).abs() < 1e-9);
    for bms in BOTH {
        let error = counting_error(&simulation, bms);
        assert!(error.abs() < 1e-4, "{bms:?}: {error}");
        assert_eq!(freshness(&simulation, bms), Freshness::Valid);
    }
}

#[test]
fn a_run_repeats_exactly_and_another_seed_differs() {
    let run = |seed| {
        let mut simulation = Simulation::new(Scenario {
            seed,
            errors: Errors {
                currents: [ChannelError {
                    noise: 2.0,
                    ..ChannelError::default()
                }; 2],
                cells: ChannelError {
                    noise: 0.002,
                    ..ChannelError::default()
                },
                lost_messages: 0.05,
                lost_readings: 0.05,
                ..Errors::default()
            },
            ..Scenario::default()
        });
        let mut lines = Vec::new();
        simulation
            .run_with(60, |report| {
                lines.push(report.to_string());
                Ok::<_, ()>(())
            })
            .unwrap();
        lines
    };

    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

#[test]
fn a_charge_ends_at_4_10_volts() {
    let mut simulation = Simulation::new(Scenario {
        profile: Profile::Charge,
        charge: 0.85,
        ..Scenario::default()
    });
    simulation.run(60);
    assert!((simulation.current() + 12.0).abs() < 1e-6);
    simulation.run(2 * 3_600);

    assert!(simulation.current().abs() < 1e-6);
    let highest = BOTH.map(|bms| simulation.pack(bms).voltage_range(0.0).1);
    let highest = highest[0].max(highest[1]);
    assert!((4.08..4.10).contains(&highest), "{highest} V");
    assert!(counting_error(&simulation, Bms::Rear).abs() < 1e-4);
}

/// The BMS measures the offset before the contactors close. The gain stays,
/// because the parameter is not set. The error of one shunt does not reach
/// the other BMS.
#[test]
fn the_errors_of_the_shunt_reach_the_counter() {
    for (offset, gain, expected) in [(0.5, 0.0, 0.0), (0.0, 0.05, 0.05), (-0.5, -0.05, -0.05)] {
        let wrong = ChannelError {
            offset,
            gain,
            noise: 0.0,
        };
        for (bms, currents) in [
            (Bms::Front, [wrong, ChannelError::default()]),
            (Bms::Rear, [ChannelError::default(), wrong]),
        ] {
            let mut simulation = with_errors(Errors {
                currents,
                ..Errors::default()
            });
            simulation.run(600);

            for other in BOTH {
                let expected = if other == bms { expected } else { 0.0 };
                let error = counting_error(&simulation, other);
                assert!((error - expected).abs() < 1e-3, "{other:?}: {error}");
            }
        }
    }
}

/// Nothing that a BMS counts comes over the bus.
#[test]
fn lost_messages_lose_no_charge() {
    let mut simulation = with_errors(Errors {
        lost_messages: 0.2,
        ..Errors::default()
    });
    simulation.run(601);

    assert!(simulation.is_connected());
    for bms in BOTH {
        let error = counting_error(&simulation, bms);
        assert!(error.abs() < 1e-3, "{bms:?}: {error}");
    }
}

#[test]
fn a_silent_bus_opens_the_contactors_until_it_returns() {
    let mut simulation = with_errors(fault(Fault::BusSilent, 10.0, 12.0));
    simulation.run(10);
    assert!(simulation.is_connected());
    simulation.run(1);
    for bms in BOTH {
        assert_eq!(
            state(&simulation, bms),
            BmsState::Blocked(BlockReason::CommandLost)
        );
    }
    assert_eq!(simulation.current(), 0.0);
    simulation.run(3);
    assert!(simulation.is_connected());
}

/// The VCM opens the string in time, so nothing trips.
#[test]
fn a_silent_cell_board_opens_the_string_until_it_answers() {
    let mut simulation = with_errors(fault(
        Fault::BoardSilent {
            bms: Bms::Rear,
            board: 3,
        },
        10.0,
        20.0,
    ));
    simulation.run(10);
    assert_eq!(freshness(&simulation, Bms::Rear), Freshness::Valid);
    simulation.run(1);
    assert_eq!(freshness(&simulation, Bms::Rear), Freshness::Invalid);
    assert_eq!(freshness(&simulation, Bms::Front), Freshness::Valid);
    simulation.run(2);
    let request = |bms| simulation.controller(bms).outputs().status.open_request;
    assert_eq!(request(Bms::Rear), Some(OpenReason::MeasurementLost));
    assert_eq!(request(Bms::Front), None);
    for bms in BOTH {
        assert_eq!(state(&simulation, bms), BmsState::Following, "{bms:?}");
    }
    assert!(!simulation.is_connected());
    assert_eq!(simulation.current(), 0.0);
    simulation.run(10);
    assert_eq!(freshness(&simulation, Bms::Rear), Freshness::Valid);
    assert!(simulation.is_connected());
}

/// The BMS sets its limits to zero with the open request, and the car follows
/// them.
#[test]
fn an_open_request_opens_the_contactors_without_load() {
    // At 10 s of the cycle the current is highest.
    let silent = Fault::BoardSilent {
        bms: Bms::Front,
        board: 0,
    };
    let mut simulation = with_errors(fault(silent, 129.4, 135.0));
    simulation.run(129);
    let mut before = simulation.current();
    let mut highest = before;
    let mut waited = 0;
    while simulation.is_connected() {
        before = simulation.current();
        highest = highest.max(before);
        simulation.step();
        let status = simulation.controller(Bms::Front).outputs().status;
        waited += u32::from(status.open_request.is_some());
        assert_eq!(status.state, BmsState::Following);
        assert_eq!(state(&simulation, Bms::Rear), BmsState::Following);
        assert!(waited < 100);
    }

    assert!(highest > 50.0, "{highest} A");
    assert!(before.abs() < 5.5, "{before} A");
    assert!(waited > 5, "{waited} steps");
}

/// The other BMS sees that the current stops, and has nothing to trip on.
#[test]
fn a_broken_shunt_lead_trips_its_own_bms() {
    for (bms, other) in [(Bms::Front, Bms::Rear), (Bms::Rear, Bms::Front)] {
        let mut simulation = with_errors(fault(Fault::ShuntLead(bms), 130.0, 131.0));
        simulation.run(130);
        for _ in 0..10 {
            simulation.step();
            assert_eq!(state(&simulation, bms), BmsState::Following);
        }
        simulation.step();
        let tripped = BmsState::Tripped(TripReason::CurrentHigh);
        assert_eq!(state(&simulation, bms), tripped);
        simulation.run(1);
        assert_eq!(state(&simulation, bms), tripped);
        assert_eq!(state(&simulation, other), BmsState::Following);
        assert_eq!(simulation.current(), 0.0);
    }
}

#[test]
fn a_bms_that_restarts_opens_the_string_and_closes_again() {
    // At 10 s of the cycle the current is highest.
    for bms in BOTH {
        let mut simulation = with_errors(fault(Fault::Down(bms), 130.005, 130.3));
        simulation.run(130);
        assert!(simulation.is_connected());
        for _ in 0..35 {
            simulation.step();
        }
        assert_eq!(
            state(&simulation, bms),
            BmsState::Blocked(BlockReason::Started)
        );
        assert_eq!(simulation.current(), 0.0);

        simulation.run(10);
        assert!(simulation.is_connected(), "{bms:?}");
        // The other one has counted on.
        let other = if bms == Bms::Front {
            Bms::Rear
        } else {
            Bms::Front
        };
        let error = counting_error(&simulation, other);
        assert!(error.abs() < 1e-3, "{other:?}: {error}");
    }
}

#[test]
fn the_shunt_does_not_see_the_balancing() {
    let mut simulation = Simulation::new(Scenario {
        profile: Profile::Rest,
        charge: 0.9,
        spread: Spread::NONE,
        ..Scenario::default()
    });
    simulation.run(2);
    let counted = simulation.controller(Bms::Front).counted();
    let mut cells = [false; CELLS];
    cells[7] = true;
    simulation.pack_mut(Bms::Front).balance(cells);
    simulation.run(3_600);

    let pack = simulation.pack(Bms::Front);
    let lost = (pack.cells()[8].charge() - pack.cells()[7].charge()) * 130.0;
    assert!((0.08..0.085).contains(&lost), "{lost} Ah");
    assert_eq!(simulation.controller(Bms::Front).counted(), counted);
}

#[test]
fn a_cold_pack_sags_more_and_warms_up() {
    let lowest = |temperature| {
        let mut simulation = Simulation::new(Scenario {
            temperature,
            ..Scenario::default()
        });
        let mut lowest = f64::INFINITY;
        simulation
            .run_with(1_200, |report| {
                lowest = lowest.min(report.front.cells.0);
                Ok::<_, ()>(())
            })
            .unwrap();
        (lowest, Report::new(&simulation).front.temperature.0)
    };
    let (warm, _) = lowest(20.0);
    let (cold, after) = lowest(-10.0);

    assert!(cold < warm - 0.2, "{cold} V and {warm} V");
    assert!(after > -9.5, "{after} °C");
}

#[test]
fn a_line_has_a_value_for_every_column() {
    let simulation = Simulation::new(Scenario::default());
    let line = Report::new(&simulation).to_string();
    let columns = |line: &str| line.split(',').count();

    assert_eq!(columns(&line), columns(&Report::header()));
}
