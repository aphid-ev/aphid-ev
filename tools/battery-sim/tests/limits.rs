//! The current limits of `bms-control` against the simulated battery. The
//! cells are read every 100 ms, a reading takes 77 ms and the inverter
//! follows in 50 ms.

use aphid_can::Bms;
use battery_sim::{ChannelError, Errors, Profile, Report, Scenario, Simulation};

/// What a run did after its first seconds, where the limits rise.
struct Settled {
    /// The lowest and the highest cell voltage of the whole run.
    cells: (f64, f64),
    /// How far the current rose again after it had fallen, in either
    /// direction of flow. The cells empty or fill during the run, so the limit
    /// falls slowly, and a rise is a swing.
    swing: f64,
    /// The last current.
    current: f64,
}

impl Settled {
    fn run(scenario: Scenario, seconds: u32) -> Self {
        const SETTLE: u32 = 15;
        let mut simulation = Simulation::new(scenario);
        let mut cells = (f64::INFINITY, f64::NEG_INFINITY);
        let mut swing = 0.0_f64;
        let mut smallest = f64::INFINITY;
        for second in 0..seconds {
            for _ in 0..100 {
                simulation.step();
                let current = simulation.current();
                for bms in [Bms::Front, Bms::Rear] {
                    let (low, high) = simulation.pack(bms).voltage_range(current);
                    cells = (cells.0.min(low), cells.1.max(high));
                }
                if second >= SETTLE {
                    smallest = smallest.min(current.abs());
                    swing = swing.max(current.abs() - smallest);
                }
            }
        }
        Self {
            cells,
            swing,
            current: simulation.current(),
        }
    }
}

/// The nominal cell has 0.68 mΩ after 10 s. These are 0.5 to 1 mΩ, which is
/// half of `R` in the BMS to all of it.
const RESISTANCES: [f64; 3] = [0.74, 1.0, 1.47];

/// The driver asks for full power from a pack that is almost empty.
#[test]
fn the_discharge_settles_without_swings_above_3_volts() {
    for resistance in RESISTANCES {
        let run = Settled::run(
            Scenario {
                profile: Profile::Constant(250),
                charge: 0.06,
                resistance,
                temperature: 25.0,
                ..Scenario::default()
            },
            60,
        );
        let Settled {
            cells,
            swing,
            current,
        } = run;
        assert!(swing < 2.0, "{resistance}: {swing} A");
        assert!((3.15..3.21).contains(&cells.0), "{resistance}: {cells:?}");
        assert!((20.0..249.0).contains(&current), "{resistance}: {current}");
    }
}

#[test]
fn the_charge_settles_without_swings_below_4_15_volts() {
    for resistance in RESISTANCES {
        let run = Settled::run(
            Scenario {
                profile: Profile::Constant(-100),
                charge: 0.85,
                resistance,
                temperature: 25.0,
                ..Scenario::default()
            },
            60,
        );
        let Settled {
            cells,
            swing,
            current,
        } = run;
        assert!(swing < 2.0, "{resistance}: {swing} A");
        assert!((4.09..4.13).contains(&cells.1), "{resistance}: {cells:?}");
        assert!((-99.0..-10.0).contains(&current), "{resistance}: {current}");
    }
}

/// Cold cells have a higher resistance, and so has the table of the BMS.
#[test]
fn a_cold_pack_settles_too() {
    for temperature in [-10.0, 0.0, 10.0] {
        let run = Settled::run(
            Scenario {
                profile: Profile::Constant(250),
                charge: 0.3,
                temperature,
                ..Scenario::default()
            },
            60,
        );
        let Settled { cells, swing, .. } = run;
        assert!(swing < 2.0, "{temperature} °C: {swing} A");
        assert!(cells.0 > 3.15, "{temperature} °C: {cells:?}");
    }
}

#[test]
fn a_drive_until_empty_never_reaches_an_open_request() {
    let mut simulation = Simulation::new(Scenario {
        charge: 0.15,
        errors: Errors {
            cells: ChannelError {
                noise: 0.002,
                ..ChannelError::default()
            },
            lost_messages: 0.01,
            lost_readings: 0.01,
            ..Errors::default()
        },
        ..Scenario::default()
    });
    let mut lowest = f64::INFINITY;
    simulation
        .run_with(1_800, |report| {
            lowest = lowest.min(report.front.cells.0).min(report.rear.cells.0);
            Ok::<_, ()>(())
        })
        .unwrap();

    assert!(simulation.is_connected());
    assert!((3.10..3.25).contains(&lowest), "{lowest} V");
}

/// No regeneration below 2 °C.
#[test]
fn a_cold_pack_is_not_charged() {
    let mut simulation = Simulation::new(Scenario {
        temperature: -5.0,
        ..Scenario::default()
    });
    simulation
        .run_with(300, |report: Report| {
            assert_eq!(report.front.status.charge_limit.as_deciamperes(), 0);
            // The current fades while the inverter follows.
            assert!(report.current > -0.1, "{} A", report.current);
            Ok::<_, ()>(())
        })
        .unwrap();
}
