//! The balancing after a charge, on the simulated battery.

use aphid_can::Bms;
use battery_sim::{ChannelError, Errors, Profile, Scenario, Simulation, Spread};
use bms_control::Config;
use bms_control::inputs::{BOARDS, CELLS_PER_BOARD, PerCell};
use ecu_core::Millivolts;

/// The difference that the VCM counts as balanced, in V.
const MARGIN: f64 = 0.005;

/// The front pack begins 8 mV above the rear one. Ten hours take about 6 mV,
/// see "When balancing ends" on the `bms` wiki page.
#[test]
fn two_packs_with_different_charge_balance_in_ten_hours() {
    let mut config = Config::default();
    // Above the 4.10 V where the simulated charge ends, also with the offset.
    config.limits.highest_voltage = Millivolts::new(4_110);
    let mut simulation = Simulation::new(Scenario {
        config,
        profile: Profile::Charge,
        charge: 0.88,
        front_excess: 0.008,
        spread: Spread {
            charge: 0.0,
            ..Spread::default()
        },
        stored_error: Some(0.0),
        errors: Errors {
            // The table of the filter is this much above that of the
            // simulated cells here. It is another error than the one that is
            // tested.
            cells: ChannelError {
                offset: 0.0026,
                ..ChannelError::default()
            },
            ..Errors::default()
        },
        ..Scenario::default()
    });
    let difference = |simulation: &Simulation| {
        let [front, rear] =
            [Bms::Front, Bms::Rear].map(|bms| simulation.pack(bms).voltage_range(0.0));
        front.1.max(rear.1) - front.0.min(rear.0)
    };
    let balancing = |simulation: &Simulation| {
        [Bms::Front, Bms::Rear].map(|bms| simulation.controller(bms).outputs().balancing)
    };

    // The charge takes a few minutes, and nothing is balanced meanwhile.
    simulation.run(60);
    assert!(simulation.current() < -10.0);
    assert_eq!(balancing(&simulation), [PerCell::default(); 2]);
    simulation.run(20 * 60);
    assert_eq!(simulation.current(), 0.0);
    assert!(difference(&simulation) > 1.5 * MARGIN);

    for hour in 1..=10 {
        simulation.run(3_600);
        let front = [[hour < 10; CELLS_PER_BOARD]; BOARDS];
        assert_eq!(balancing(&simulation), [front, PerCell::default()]);
        let error = simulation.charge_error();
        assert!(error < 0.002, "{:.3} %", error * 100.0);
    }
    // It has ended by itself, 2 mV above the lowest cell.
    let end = difference(&simulation);
    assert!(end < 0.003, "{:.1} mV", end * 1_000.0);
    // The shunt does not see the current through the resistors.
    let counted = simulation.controller(Bms::Front).counted();
    assert!((counted - simulation.delivered()).abs() < 1.0);
}
