//! From the key to the torque request, and back to sleep.

use can2::{BmsState, Direction, OpenReason, TripReason};
use ecu_core::{Millimetres, Ratio, Speed};
use proptest::prelude::*;
use vcm_common::link::{MainState, MonitorFault, STOP_TIMEOUT, STOP_TORQUE_TIMEOUT};
use vcm_common::torque::DIRECTION_CHANGE_RPM;
use vcm_control::contactors::State;
use vcm_control::{Fault, Faults};

use crate::car::{Car, FRONT, Lever, NO_CABLE, REAR};

/// The motor speed at about 27 km/h.
const CRUISE: i16 = 2_000;

/// A car in D that asks for all torque.
fn at_full_torque() -> Car {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(CRUISE);
    car.pedal = 100;
    car.run(2_000);
    assert!((149_000..=150_000).contains(&car.torque()));
    car
}

#[test]
fn the_key_start_the_lever_and_the_pedal_make_it_drive() {
    let mut car = Car::new();
    car.step();
    assert_eq!(car.state(), MainState::On);
    car.run_to(|state| state == State::Closed);
    car.pedal = 100;
    car.run(1_000);
    assert_eq!(car.state(), MainState::On);
    assert_eq!(car.torque(), 0);

    car.start = true;
    car.step();
    car.start = false;
    car.run(1_000);
    assert_eq!(car.state(), MainState::Ready);
    assert_eq!(car.torque(), 0);

    car.brake = true;
    car.shift(Lever::Pulled);
    assert_eq!(car.state(), MainState::Drive);
    assert_eq!(car.torque(), 0);
    car.brake = false;
    car.run(2_000);
    assert!((149_000..=150_000).contains(&car.torque()));

    // A push selects neutral, also while driving.
    car.rpm = Some(CRUISE);
    car.lever = Lever::Pushed;
    car.step();
    assert_eq!(car.state(), MainState::Ready);
    assert_eq!(car.torque(), 0);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn reverse_gives_negative_torque() {
    let mut car = Car::driving(Lever::Pushed);
    assert_eq!(car.outputs.monitor.direction, Direction::Reverse);
    car.pedal = 100;
    car.run(2_000);
    assert!((-75_000..=-74_000).contains(&car.torque()));
}

#[test]
fn a_start_before_the_contactors_close_is_remembered() {
    let mut car = Car::new();
    car.run(100);
    car.start = true;
    car.step();
    car.start = false;
    car.run_to(|state| state == State::OpeningPrecharge);
    assert_eq!(car.state(), MainState::On);
    car.run_to(|state| state == State::Closed);
    assert_eq!(car.state(), MainState::Ready);
}

#[test]
fn a_key_off_forgets_the_start() {
    let mut car = Car::new();
    car.start = true;
    car.run(100);
    car.start = false;
    car.key = false;
    car.run(200);
    assert_eq!(car.state(), MainState::Off);
    car.key = true;
    car.run_to(|state| state == State::Closed);
    car.run(1_000);
    assert_eq!(car.state(), MainState::On);
}

/// `Fault::MeasurementDisagreement` refuses the next close, so also ready
/// mode. The brake switches and the gear lever do not.
#[test]
fn a_recorded_fault_refuses_ready_mode_but_does_not_end_it() {
    let disagree = |car: &mut Car| {
        car.link_error = 20_100;
        car.run(1_100);
        assert_eq!(
            car.vcm.faults(),
            Faults::only(Fault::MeasurementDisagreement)
        );
    };
    let mut car = Car::closed();
    disagree(&mut car);
    car.start = true;
    car.run(100);
    assert_eq!(car.state(), MainState::On);

    let mut car = at_full_torque();
    disagree(&mut car);
    assert_eq!(car.state(), MainState::Drive);
    assert!(car.torque() > 100_000);
}

/// The speed at which D is accepted follows the parameters: 3 km/h is 225.3
/// rpm with the default ones.
#[test]
fn the_motor_speed_and_the_drivetrain_decide_whether_d_is_accepted() {
    let accepted = |rpm: Option<i16>, change: fn(&mut Car)| {
        let mut car = Car::ready();
        change(&mut car);
        assert_eq!(car.config.check(), Ok(()));
        car.rpm = rpm;
        car.shift(Lever::Pulled);
        car.state() == MainState::Drive
    };
    let slower: fn(&mut Car) = |car| {
        car.config.standstill_speed = ecu_core::Speed::from_deci_kmh(10);
    };
    let third_gear: fn(&mut Car) = |car| {
        car.config.drivetrain.gear = ecu_core::Ratio::from_thousandths(1_260);
        car.config.torque.regeneration.zero_below = ecu_core::Speed::from_kmh(6);
    };

    for sign in [1, -1] {
        assert!(accepted(Some(225 * sign), |_| {}));
        assert!(!accepted(Some(226 * sign), |_| {}));
        assert!(accepted(Some(75 * sign), slower));
        assert!(!accepted(Some(76 * sign), slower));
        assert!(accepted(Some(137 * sign), third_gear));
        assert!(!accepted(Some(138 * sign), third_gear));
    }
    assert!(!accepted(None, |_| {}));
}

/// The cables that the wiki page lists, 13, 20, 32 and 63 A.
const CABLES: [u32; 4] = [1_600, 1_100, 500, 250];

/// The contactors close as usual, and no fault is latched.
#[test]
fn a_car_with_a_cable_becomes_ready_and_does_not_drive() {
    for cable in CABLES {
        let mut car = Car::new();
        car.proximity = cable;
        car.run_to(|state| state == State::Closed);
        car.start = true;
        car.brake = true;
        car.step();
        car.start = false;
        assert_eq!(car.state(), MainState::Ready);
        for lever in [Lever::Pulled, Lever::Pushed] {
            car.shift(lever);
            assert_eq!(car.state(), MainState::Ready, "{cable} mV");
        }
        car.pedal = 100;
        car.brake = false;
        car.run(1_000);
        assert_eq!(car.torque(), 0);
        assert!(car.vcm.faults().is_empty());
    }
}

/// The step that was refused is not remembered, also not when the lever is
/// held while the cable is removed.
#[test]
fn a_direction_is_accepted_again_after_the_cable_is_removed() {
    let mut car = Car::ready();
    car.proximity = 500;
    car.lever = Lever::Pulled;
    car.run(1_000);
    car.proximity = NO_CABLE;
    car.run(1_000);
    assert_eq!(car.state(), MainState::Ready);
    car.lever = Lever::Rest;
    car.run(1_000);
    assert_eq!(car.state(), MainState::Ready);

    car.shift(Lever::Pulled);
    assert_eq!(car.state(), MainState::Drive);
}

/// A wire that is shorted to ground reads as a cable, and must not stop the car
/// on the road.
#[test]
fn a_cable_seen_while_driving_changes_only_the_next_step() {
    for (lever, back) in [
        (Lever::Pulled, Lever::Pushed),
        (Lever::Pushed, Lever::Pulled),
    ] {
        let mut car = Car::driving(lever);
        car.pedal = 100;
        car.run(2_000);
        let torque = car.torque();
        let direction = car.outputs.monitor.direction;
        assert_ne!(torque, 0);

        car.proximity = 0;
        for _ in 0..200 {
            car.step();
            assert!(car.torque().abs() >= torque.abs());
            assert_eq!(car.outputs.monitor.direction, direction);
        }
        assert!(car.vcm.faults().is_empty());

        car.pedal = 0;
        car.brake = true;
        car.shift(back);
        assert_eq!(car.state(), MainState::Ready);
        car.shift(lever);
        assert_eq!(car.state(), MainState::Ready);
    }
}

#[test]
fn the_brake_and_the_home_switch_leave_no_driving_torque() {
    let mut car = at_full_torque();
    car.brake = true;
    car.step();
    assert_eq!(car.torque(), 0);

    // It counts as a released pedal, so the filter still applies.
    let mut car = at_full_torque();
    car.home_switch = Some(true);
    car.run(150);
    assert!(car.torque() <= 10_000);
    car.run(2_000);
    assert!((-25_000..-24_000).contains(&car.torque()));
}

/// The lever has moved on the sensor shaft, or the signals are shorted
/// together. The driver has the foot off the pedal.
#[test]
fn a_closed_home_switch_with_a_high_signal_gives_no_torque_and_is_recorded() {
    for signals in [[1_900, 3_100], [2_500, 2_500]] {
        let mut car = Car::driving(Lever::Pulled);
        car.signals = Some(signals);
        for _ in 0..200 {
            car.step();
            assert!(car.torque() <= 0);
        }
        assert_eq!(car.vcm.faults(), Faults::only(Fault::PedalHomeClosed));
        assert_eq!(car.state(), MainState::Drive);
        assert!(!car.is_open());
    }
}

/// The wire of the home switch breaks. The car drives on, and does not close
/// the contactors again after the key has been off.
#[test]
fn an_open_home_switch_stops_only_the_next_close() {
    let mut car = at_full_torque();
    car.home_switch = Some(false);
    car.run(2_000);
    assert!(car.vcm.faults().is_empty());
    car.pedal = 0;
    car.run(2_000);
    assert_eq!(car.vcm.faults(), Faults::only(Fault::PedalHomeOpen));
    car.pedal = 100;
    car.run(2_000);
    assert_eq!(car.state(), MainState::Drive);
    assert!(car.torque() > 149_000);

    car.key = false;
    car.run(3_000);
    assert!(car.is_open());
    car.assert_stays_open();
}

#[test]
fn a_normal_press_and_release_is_no_fault() {
    let mut car = Car::driving(Lever::Pulled);
    car.rpm = Some(CRUISE);
    for _ in 0..3 {
        for percent in (0..=100).chain((0..=100).rev()) {
            car.pedal = percent;
            car.run(20);
        }
        car.run(3_000);
    }
    assert!(car.vcm.faults().is_empty());
}

/// The torque is gone in the first step without a valid value. The faults come
/// later, when it stays away.
#[test]
fn a_missing_value_removes_the_torque_at_once() {
    type Break = fn(&mut Car);
    let breaks: [Break; 2] = [|car| car.accelerator_open = true, |car| car.rpm = None];
    for break_car in breaks {
        let mut car = at_full_torque();
        break_car(&mut car);
        car.step();
        assert_eq!(car.torque(), 0);
        assert_eq!(car.state(), MainState::Drive);
        assert!(car.vcm.faults().is_empty());
    }
}

#[test]
fn a_fault_that_opens_the_contactors_removes_the_torque_in_the_same_step() {
    type Break = fn(&mut Car);
    let faults: [(Break, Fault); 3] = [
        (|car| car.interlock = false, Fault::InterlockOpen),
        (
            |car| car.packs[REAR].open_request = Some(OpenReason::CellVoltageLow),
            Fault::BmsOpenRequest,
        ),
        (
            |car| car.packs[FRONT].state = Some(BmsState::Tripped(TripReason::CurrentHigh)),
            Fault::BmsTrip,
        ),
    ];
    for (break_car, fault) in faults {
        let mut car = at_full_torque();
        break_car(&mut car);
        car.step();
        assert!(car.vcm.faults().contains(fault));
        assert_eq!(car.state(), MainState::Fault);
        assert_eq!(car.torque(), 0);
    }
}

#[test]
fn a_unit_that_is_lost_removes_the_torque() {
    type Break = fn(&mut Car);
    let units: [(Break, Fault); 2] = [
        (|car| car.inverter_silent = true, Fault::InverterLost),
        (|car| car.packs[REAR].silent = true, Fault::RearBmsLost),
    ];
    for (silence, fault) in units {
        let mut car = at_full_torque();
        silence(&mut car);
        car.run(100);
        assert_eq!(car.vcm.faults(), Faults::only(fault));
        assert_eq!(car.state(), MainState::Fault);
        assert_eq!(car.torque(), 0);
    }
}

/// The torque is gone in the same step, and the contactors open when the
/// current has fallen.
#[test]
fn a_monitor_that_asks_for_a_stop_gets_a_controlled_open() {
    let mut car = at_full_torque();
    car.current = 1_000;
    car.monitor_fault = Some(MonitorFault::TorqueRequest);
    car.step();
    assert_eq!(car.vcm.faults(), Faults::only(Fault::MonitorStopRequest));
    assert_eq!(car.state(), MainState::Fault);
    assert_eq!(car.torque(), 0);
    car.run(200);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert!(!car.is_open());

    car.current = 0;
    car.run(20);
    assert!(car.is_open());
    assert!(!car.outputs.monitor.safe_power_request);
    car.assert_stays_open();
    assert_eq!(car.vcm.faults(), Faults::only(Fault::MonitorStopRequest));
}

/// The monitor cuts safe power when the stop takes too long. The main
/// application is done well before that, also when the current stays.
#[test]
fn a_stop_is_done_before_the_monitor_cuts_safe_power() {
    let mut car = at_full_torque();
    car.current = 1_000;
    let start = car.now;
    car.monitor_fault = Some(MonitorFault::DirectionChange);
    while car.torque() != 0 {
        car.step();
    }
    assert!(car.now - start <= STOP_TORQUE_TIMEOUT.as_millis() / 2);
    while car.outputs.monitor.safe_power_request {
        car.step();
        assert_eq!(car.torque(), 0);
    }
    assert!((1_000..STOP_TIMEOUT.as_millis() - 300).contains(&(car.now - start)));
}

/// A close carries no load, so it is abandoned at once.
#[test]
fn a_monitor_that_asks_for_a_stop_during_a_close_abandons_it() {
    let mut car = Car::new();
    car.run_to(|state| matches!(state, State::Precharging { .. }));
    car.monitor_fault = Some(MonitorFault::AcceleratorSignal);
    car.step();
    assert!(car.is_open());
    assert!(!car.outputs.monitor.safe_power_request);
    car.assert_stays_open();
}

/// 100 A less 5 A for the converter, at 360 V and 80 %, are 27.4 kW, which is
/// 65.3 Nm at 4000 rpm.
#[test]
fn the_lower_limit_of_the_two_packs_counts() {
    for weak in [FRONT, REAR] {
        let mut car = at_full_torque();
        car.rpm = Some(4_000);
        car.packs[weak].limit_drop = [1_000, 2_000];
        car.step();
        assert!(
            (65_000..=65_500).contains(&car.torque()),
            "{}",
            car.torque()
        );

        // The weak pack takes no charge.
        car.pedal = 0;
        car.run(2_000);
        assert_eq!(car.torque(), 0);
    }
}

/// The key counts as off after 100 ms.
#[test]
fn a_key_off_while_driving_unloads_and_then_opens() {
    let mut car = at_full_torque();
    car.current = 1_000;
    car.key = false;
    car.run(100);
    assert_eq!(car.state(), MainState::Drive);
    assert!(car.torque() > 100_000);
    car.step();
    assert_eq!(car.state(), MainState::Off);
    assert_eq!(car.torque(), 0);
    assert_eq!(car.vcm.contactor_state(), State::Unloading);
    assert!(!car.is_open());
    car.current = 0;
    car.run(200);
    assert_eq!(car.vcm.contactor_state(), State::Open);
    assert!(car.vcm.faults().is_empty());
}

/// Runs until the VCM lets go of its supply, and gives the time since the
/// contactors opened.
fn time_to_release(car: &mut Car) -> u32 {
    let opened = car.run_to(|state| state.is_open());
    for _ in 0..2_000 {
        if !car.is_powered() {
            return car.now - 10 - opened;
        }
        car.step();
    }
    panic!("it stays powered");
}

#[test]
fn it_sleeps_when_the_link_is_discharged() {
    let mut car = Car::closed();
    car.link_decay = 99;
    assert!(car.is_powered());
    car.key = false;
    let time = time_to_release(&mut car);
    assert!((1_000..5_000).contains(&time), "{time}");
    assert!(car.link < 40_000, "{}", car.link);
    assert!(car.vcm.faults().is_empty());
}

#[test]
fn it_sleeps_10_s_after_the_contactors_opened_at_the_latest() {
    // The link stays charged, or a BMS no longer tells its voltage.
    let mut car = Car::closed();
    car.link_decay = 100;
    car.key = false;
    assert_eq!(time_to_release(&mut car), 10_000);

    let mut car = Car::closed();
    car.key = false;
    car.run_to(|state| state == State::Opening);
    car.packs[REAR].silent = true;
    assert_eq!(time_to_release(&mut car), 10_000);
}

/// The inverter has lost its supply, so its silence is no fault. The key comes
/// back before the VCM is asleep.
#[test]
fn an_inverter_that_is_switched_off_is_not_lost() {
    let mut car = Car::closed();
    car.key = false;
    time_to_release(&mut car);
    // It still sends for a moment.
    car.run(50);
    car.inverter_silent = true;
    car.run(5_000);
    assert!(car.vcm.faults().is_empty());
    assert!(!car.is_powered());

    car.key = true;
    car.step();
    assert!(car.is_powered());
    car.run(200);
    car.inverter_silent = false;
    car.run_to(|state| state == State::Closed);
    assert!(car.vcm.faults().is_empty());

    // From its first status on it is tracked again.
    car.inverter_silent = true;
    car.run(100);
    assert_eq!(car.vcm.faults(), Faults::only(Fault::InverterLost));
}

/// Something the driver, the road or a unit does.
#[derive(Debug, Clone, Copy)]
enum Event {
    Key(bool),
    Start(bool),
    Brake(bool),
    Lever(Lever),
    Pedal(u16),
    HomeSwitch(Option<bool>),
    AcceleratorOpen(bool),
    Speed(Option<i16>),
    Interlock(bool),
    Limits(usize, [u16; 2]),
    InverterSilent(bool),
}

impl Event {
    fn any() -> impl Strategy<Value = Self> {
        let lever = prop_oneof![Just(Lever::Rest), Just(Lever::Pulled), Just(Lever::Pushed)];
        let speed = prop_oneof![Just(0), -400..=400i16, -9_000..=9_000i16];
        prop_oneof![
            1 => proptest::bool::weighted(0.8).prop_map(Self::Key),
            4 => any::<bool>().prop_map(Self::Start),
            8 => any::<bool>().prop_map(Self::Brake),
            8 => lever.prop_map(Self::Lever),
            8 => (0..=100u16).prop_map(Self::Pedal),
            1 => any::<Option<bool>>().prop_map(Self::HomeSwitch),
            1 => any::<bool>().prop_map(Self::AcceleratorOpen),
            8 => proptest::option::weighted(0.9, speed).prop_map(Self::Speed),
            1 => proptest::bool::weighted(0.9).prop_map(Self::Interlock),
            2 => (0..2usize, any::<[bool; 2]>())
                .prop_map(|(pack, empty)| Self::Limits(pack, empty.map(|on| if on { 2_000 } else { 0 }))),
            1 => proptest::bool::weighted(0.1).prop_map(Self::InverterSilent),
        ]
    }

    fn apply(self, car: &mut Car) {
        match self {
            Self::Key(on) => car.key = on,
            Self::Start(on) => car.start = on,
            Self::Brake(on) => car.brake = on,
            Self::Lever(lever) => car.lever = lever,
            Self::Pedal(percent) => car.pedal = percent,
            Self::HomeSwitch(closed) => car.home_switch = closed,
            Self::AcceleratorOpen(on) => car.accelerator_open = on,
            Self::Speed(rpm) => car.rpm = rpm,
            Self::Interlock(closed) => car.interlock = closed,
            Self::Limits(pack, drop) => car.packs[pack].limit_drop = drop,
            Self::InverterSilent(on) => car.inverter_silent = on,
        }
    }
}

proptest! {
    /// With any accepted parameters, the main application changes from D to R
    /// only at a speed where the monitor allows it.
    #[test]
    fn no_accepted_config_changes_the_direction_where_the_monitor_trips(
        gear in 500..=4_000u16,
        final_drive in 3_000..=6_000u16,
        circumference in 1_500..=2_500u16,
        standstill in 10..=50u16,
        rpm in -1_000..=1_000i16,
    ) {
        let mut car = Car::driving(Lever::Pulled);
        let config = &mut car.config;
        config.drivetrain.gear = Ratio::from_thousandths(gear);
        config.drivetrain.final_drive = Ratio::from_thousandths(final_drive);
        config.drivetrain.tyre_circumference = Millimetres::new(circumference);
        config.standstill_speed = Speed::from_deci_kmh(standstill);
        // The highest values, which leave the most drivetrains accepted.
        config.torque.regeneration.zero_below = Speed::from_kmh(10);
        config.torque.regeneration.full_from = Speed::from_kmh(20);
        prop_assume!(config.check().is_ok());

        car.rpm = Some(rpm);
        car.brake = true;
        car.shift(Lever::Pushed);
        prop_assert_eq!(car.outputs.monitor.direction, Direction::Neutral);
        car.shift(Lever::Pushed);
        if car.outputs.monitor.direction == Direction::Reverse {
            prop_assert!(rpm.unsigned_abs() <= DIRECTION_CHANGE_RPM, "{rpm} rpm");
        }
    }

    /// Whatever the driver does, there is torque only in drive, and with the
    /// brake applied only against the motion.
    #[test]
    fn no_torque_outside_drive_and_none_that_accelerates_with_the_brake(
        events in proptest::collection::vec((Event::any(), 1..60u32), 1..60),
    ) {
        let mut car = Car::driving(Lever::Pulled);
        for (event, steps) in events {
            event.apply(&mut car);
            for _ in 0..steps {
                car.step();
                let torque = car.torque();
                let driving = car.state() == MainState::Drive;
                prop_assert!(driving || torque == 0, "{:?}", car.state());
                if torque != 0 {
                    prop_assert_eq!(car.vcm.contactor_state(), State::Closed);
                    if car.brake {
                        prop_assert_ne!(torque > 0, car.rpm.unwrap() > 0);
                    }
                }
            }
        }
    }
}
