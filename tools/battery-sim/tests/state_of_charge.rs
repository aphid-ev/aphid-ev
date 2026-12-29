//! The filter for the state of charge against the simulated battery. The cells
//! have two time constants and their own table of the open-circuit voltage, so
//! the filter does not get cells that follow its own model.

use battery_sim::{ChannelError, Errors, Fault, Profile, Scenario, Simulation, Spread, TimedFault};
use bms_control::Config;
use bms_control::limits::Microohms;
use bms_control::state_of_charge::{AmpereSeconds, ChargeConfig};
use can2::Bms;

const BOTH: [Bms; 2] = [Bms::Front, Bms::Rear];

/// The largest error of any cell in both packs, from 0 to 1.
fn error(simulation: &Simulation) -> f64 {
    BOTH.into_iter()
        .flat_map(|bms| {
            let (application, _) = simulation
                .controller(bms)
                .application(simulation.now())
                .unwrap();
            let estimated = application.estimate().unwrap().cells().iter().flatten();
            let cells = simulation.pack(bms).cells();
            estimated
                .zip(cells)
                .map(|(estimate, cell)| (f64::from(estimate.charge()) - cell.charge()).abs())
                .collect::<Vec<_>>()
        })
        .fold(0.0, f64::max)
}

/// Three hours of driving from 90 %, and the error at the end.
fn drive(scenario: Scenario) -> f64 {
    let mut simulation = Simulation::new(Scenario {
        charge: 0.9,
        ..scenario
    });
    simulation.run(3 * 3_600);
    assert!(simulation.is_connected());
    error(&simulation)
}

/// The same with cells that are all alike, so that `scenario` has only the
/// fault that the test is about.
fn drive_alike(scenario: Scenario) -> f64 {
    drive(Scenario {
        spread: Spread::NONE,
        ..scenario
    })
}

fn with_filter(change: impl Fn(&mut ChargeConfig)) -> Scenario {
    let mut config = Config::default();
    change(&mut config.charge);
    assert_eq!(config.check(), Ok(()));
    Scenario {
        config,
        ..Scenario::default()
    }
}

fn with_errors(errors: Errors) -> Scenario {
    Scenario {
        errors,
        ..Scenario::default()
    }
}

#[track_caller]
fn assert_below(error: f64, limit: f64) {
    assert!(error < limit, "{:.2} %", error * 100.0);
}

#[test]
fn three_hours_with_cells_that_differ() {
    assert_below(drive(Scenario::default()), 0.03);
}

/// The cells differ by 1 % of their capacity, as a standard deviation. The
/// weakest of all 96 cells then has almost 3 % less, on top of the 5 % by
/// which the parameter is wrong. This seed was the worst of six.
#[test]
fn three_hours_with_a_wrong_capacity_and_cells_that_differ() {
    let capacity = AmpereSeconds::new(468_000 / 100 * 95);
    let scenario = Scenario {
        seed: 5,
        ..with_filter(|config| config.capacity = capacity)
    };
    assert_below(drive(scenario), 0.05);
}

#[test]
fn three_hours_with_a_wrong_gain() {
    for gain in [0.05, -0.05] {
        let wrong = ChannelError {
            gain,
            ..ChannelError::default()
        };
        let errors = Errors {
            currents: [wrong; 2],
            ..Errors::default()
        };
        assert_below(drive_alike(with_errors(errors)), 0.04);
    }
}

#[test]
fn three_hours_with_a_wrong_capacity() {
    for percent in [95, 105] {
        let capacity = AmpereSeconds::new(468_000 / 100 * percent);
        let scenario = with_filter(|config| config.capacity = capacity);
        assert_below(drive_alike(scenario), 0.04);
    }
}

/// The BMS measures the offset before the contactors close, so this one comes
/// after that.
#[test]
fn three_hours_with_an_offset_of_the_current() {
    let mut simulation = Simulation::new(Scenario {
        charge: 0.9,
        spread: Spread::NONE,
        ..Scenario::default()
    });
    simulation.run(5);
    assert!(simulation.is_connected());
    for current in &mut simulation.errors_mut().currents {
        current.offset = 0.5;
    }
    simulation.run(3 * 3_600);
    assert_below(error(&simulation), 0.04);
}

#[test]
fn three_hours_with_a_resistance_that_is_50_percent_too_high() {
    let scenario = with_filter(|config| {
        config.fast_resistance = Microohms::new(900);
        config.slow_resistance = Microohms::new(450);
    });
    assert_below(drive_alike(scenario), 0.04);
}

/// The table is too low or too high when every voltage is the other way.
#[test]
fn three_hours_with_a_table_that_is_10_millivolts_wrong() {
    for offset in [0.01, -0.01] {
        let errors = Errors {
            cells: ChannelError {
                offset,
                ..ChannelError::default()
            },
            ..Errors::default()
        };
        assert_below(drive_alike(with_errors(errors)), 0.04);
    }
}

#[test]
fn three_hours_after_a_wrong_start() {
    let scenario = Scenario {
        stored_error: Some(-0.15),
        ..Scenario::default()
    };
    assert_below(drive_alike(scenario), 0.04);
}

/// The cells have not relaxed, and the BMS cannot know that.
#[test]
fn a_restart_in_a_drive_keeps_the_estimate() {
    let down = Fault::Down(Bms::Rear);
    let mut simulation = Simulation::new(Scenario {
        profile: Profile::Constant(150),
        errors: Errors {
            faults: vec![TimedFault {
                fault: down,
                from: 600.0,
                to: 601.0,
            }],
            ..Errors::default()
        },
        ..Scenario::default()
    });
    simulation.run(599);
    assert_below(error(&simulation), 0.03);
    simulation.run(5);
    assert_below(error(&simulation), 0.03);
}

#[test]
fn a_run_reports_the_state_of_charge() {
    let mut simulation = Simulation::new(Scenario::default());
    simulation.run(2);
    for bms in BOTH {
        let reported = simulation.controller(bms).outputs().status.state_of_charge;
        // 80 % of the cell is 88 % between 3.40 V and 4.10 V.
        let percent = f64::from(reported.unwrap().as_half_percent()) / 2.0;
        assert!((84.0..90.0).contains(&percent), "{percent}");
    }
}
