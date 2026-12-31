//! What holds for any parameters and any driver, with both applications of the
//! VCM.

use ecu_core::Fraction;
use proptest::prelude::*;
use vcm_common::link::MonitorState;
use vcm_control::Config;
use vcm_control::contactors::State;
use vcm_control::driver::PedalCalibration;
use vcm_supervisor::monitor::DriveConditions;

use crate::car::{Car, Lever};
use crate::common::torque_parameters;
use crate::drive::Event;

prop_compose! {
    /// A config that `vcm-control` accepts.
    fn config()(
        rest in 500..2_000u16,
        full in 5_000..=9_500u16,
        torque in torque_parameters(),
    ) -> Config {
        Config {
            pedal: PedalCalibration {
                rest: Fraction::from_hundredths_of_percent(rest),
                full: Fraction::from_hundredths_of_percent(full),
            },
            torque,
            ..Config::default()
        }
    }
}

/// What a driver does in a car without a fault, and the speed that follows.
fn driver() -> impl Strategy<Value = Event> {
    // The light ones are around the released limit of the monitor.
    let pedal = prop_oneof![Just(0), Just(100), 1..=30u16, 0..=100u16];
    let speed = prop_oneof![-400..=400i16, -9_000..=9_000i16];
    prop_oneof![
        4 => pedal.prop_map(Event::Pedal),
        2 => any::<bool>().prop_map(Event::Brake),
        1 => proptest::option::weighted(0.9, speed).prop_map(Event::Speed),
    ]
}

proptest! {
    /// Lifting off and braking at full pedal are among the inputs. The monitor
    /// then allows 200 ms for the torque to fall.
    #[test]
    fn the_monitor_never_trips_without_a_fault(
        config in config().prop_filter("a rule", |config| config.check().is_ok()),
        reverse in any::<bool>(),
        events in proptest::collection::vec((driver(), 1..60u32), 1..40),
    ) {
        let lever = if reverse { Lever::Pushed } else { Lever::Pulled };
        let mut car = Car::with_config(config).drive(lever);
        for (event, steps) in events {
            event.apply(&mut car);
            for _ in 0..steps {
                car.step();
                prop_assert_eq!(car.monitor_state(), MonitorState::Active);
                prop_assert_eq!(car.vcm.contactor_state(), State::Closed);
            }
        }
    }

    #[test]
    fn there_is_no_safe_power_with_the_interlock_open(
        starts_closed in any::<bool>(),
        events in proptest::collection::vec((Event::any(), 1..60u32), 1..60),
    ) {
        let mut car = if starts_closed {
            Car::driving(Lever::Pulled)
        } else {
            Car::new()
        };
        for (event, steps) in events {
            event.apply(&mut car);
            for _ in 0..steps {
                car.step();
                prop_assert!(car.interlock || !car.monitor_outputs.safe_power);
            }
        }
    }

    /// Also with one of the two switches broken. What accelerates the car is
    /// decided by the monitor's own rule, with the last speed that the inverter
    /// reported. A change of the direction while the inverter is silent is
    /// something that neither MCU can know.
    #[test]
    fn no_torque_accelerates_the_car_with_a_brake_switch_closed(
        events in proptest::collection::vec((Event::any(), 1..60u32), 1..60),
    ) {
        let mut car = Car::driving(Lever::Pulled);
        for (event, steps) in events {
            event.apply(&mut car);
            for _ in 0..steps {
                car.step();
                if car.brake {
                    let conditions = DriveConditions {
                        motor_rpm: car.reported_rpm,
                        ..DriveConditions::default()
                    };
                    let torque = car.outputs.ev_can.torque_request.torque;
                    prop_assert_eq!(conditions.accelerating(torque), 0);
                }
            }
        }
    }
}
