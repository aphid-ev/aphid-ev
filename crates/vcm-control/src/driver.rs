//! The accelerator pedal and the brake switches, from the `main-firmware`
//! wiki page under "Pedal calibration" and "Driver input faults".

use crate::fault::{Fault, Faults};
use crate::inputs::Switches;
use ecu_core::{Bounds, Debounce, Duration, Fraction, Instant, Millivolts, OutOfBounds, Timeout};
use vcm_common::accelerator::{RELEASED, SIGNAL_MAX, SIGNAL_MIN};
use vcm_common::link::Accelerator;

/// ACCEL 1 with the pedal released, as a share of the supply. Above
/// [`RELEASED`] the supervisor would never take the pedal as released, and below
/// [`SIGNAL_MIN`] the signal is an open wire. The default is the rest stop
/// planned on the `accelerator` wiki page.
pub const PEDAL_REST: Bounds<Fraction> = Bounds {
    name: "pedal rest position",
    min: SIGNAL_MIN,
    max: RELEASED,
    default: Fraction::from_hundredths_of_percent(1_360),
};
/// ACCEL 1 with the pedal at the floor, as a share of the supply. The lower
/// bound keeps at least 30 % of the supply between rest and full, so that a
/// wrong calibration cannot give full torque for a small movement.
pub const PEDAL_FULL: Bounds<Fraction> = Bounds {
    name: "pedal full position",
    min: Fraction::from_percent(50),
    max: SIGNAL_MAX,
    default: Fraction::from_hundredths_of_percent(8_280),
};
/// How far below the measured position the full position is stored, as a share
/// of the supply. The pedal then gives full torque also when the driver presses
/// it a little less hard, or when the cable has stretched. This is 1.2° of the
/// lever.
pub const FULL_MARGIN: Fraction = Fraction::from_percent(1);
/// How long the accelerator has to be implausible before it is a fault. The
/// position is gone from the first such reading, so this only decides when the
/// contactors open.
pub const ACCELERATOR_FAULT_TIME: Duration = Duration::from_millis(100);
/// How long the home switch and ACCEL 1 have to contradict each other before it
/// is a fault. The torque does not wait for it, so there is no hurry.
pub const HOME_SWITCH_FAULT_TIME: Duration = Duration::from_secs(1);
/// How far above its rest position ACCEL 1 still counts as at rest, as a share
/// of the supply. This is 0.6° of the lever, and the switch opens after 1° or
/// more.
pub const REST_TOLERANCE: Fraction = Fraction::from_hundredths_of_percent(50);
/// How long the brake switches have to disagree before it is a fault. One
/// switch closes a little before the other.
pub const BRAKE_DISAGREEMENT_TIME: Bounds<Duration> = Bounds {
    name: "time before the brake switches disagree",
    min: Duration::from_millis(200),
    max: Duration::from_secs(5),
    default: Duration::from_secs(1),
};

/// Where the pedal rests and where it is fully pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PedalCalibration {
    /// See [`PEDAL_REST`].
    pub rest: Fraction,
    /// See [`PEDAL_FULL`].
    pub full: Fraction,
}

impl PedalCalibration {
    /// Checks both positions against their bounds. The bounds do not overlap,
    /// so an accepted full position is always above the rest position.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        PEDAL_REST.check(self.rest)?;
        PEDAL_FULL.check(self.full)?;
        Ok(())
    }

    /// ACCEL 1 with the pedal at `travel`, as a share of the supply, rounded
    /// down.
    pub fn signal_at(&self, travel: Fraction) -> Fraction {
        let range = self.full.abs_diff(self.rest);
        self.rest + range * travel
    }

    /// The travel of the pedal for the readings at the ADC pins, from zero at
    /// rest to one at full. `None` while the signals or the supply are
    /// implausible, and the torque then has to be zero.
    ///
    /// ACCEL 2 falls as ACCEL 1 rises. Within the tolerance of their sum the
    /// two can give different positions, and the lower one counts. The position
    /// is therefore never above the one that the supervisor sees on ACCEL 1.
    pub fn position(&self, pins: &Accelerator) -> Option<Fraction> {
        let (signal, supply) = Self::signal(pins)?;
        let rest = supply * self.rest;
        let full = supply * self.full;
        Fraction::of(signal - rest, full - rest).map(|travel| travel.min(Fraction::ONE))
    }

    /// The lower of ACCEL 1 and the supply minus ACCEL 2, and the supply, at the
    /// sensor. `None` while the readings at the ADC pins are implausible.
    fn signal(pins: &Accelerator) -> Option<(Millivolts, Millivolts)> {
        if !pins.is_plausible() {
            return None;
        }
        let Accelerator {
            signal1,
            signal2,
            supply,
        } = pins.at_sensor();
        Some((signal1.min(supply - signal2), supply))
    }

    /// Whether ACCEL 1 at the ADC pins is at the rest position or below it.
    fn is_at_rest(&self, pins: &Accelerator) -> bool {
        let sensor = pins.at_sensor();
        sensor.signal1 <= sensor.supply * (self.rest + REST_TOLERANCE)
    }

    /// This calibration with the rest position that the pedal has now, for a
    /// request to store it. `None` when the home switch is open, when the
    /// readings at the ADC pins are implausible, or when [`Self::check`]
    /// refuses the position.
    ///
    /// Never call it without a request. A position that is learned by itself
    /// would hide a lever that has moved on the sensor shaft.
    pub fn with_rest_from(&self, pins: &Accelerator, switches: &Switches) -> Option<Self> {
        if !switches.is_pedal_home() || !pins.is_plausible() {
            return None;
        }
        let sensor = pins.at_sensor();
        let calibration = Self {
            rest: Fraction::of(sensor.signal1, sensor.supply)?,
            ..*self
        };
        calibration.check().is_ok().then_some(calibration)
    }

    /// This calibration with the full position that the pedal has now, less
    /// [`FULL_MARGIN`], for a request to store it. `None` when the home switch is
    /// closed, when the readings at the ADC pins are implausible, or when
    /// [`Self::check`] refuses the position.
    ///
    /// It takes the signal that [`Self::position`] uses, so the pedal reaches one
    /// where it is now. Nothing tells a pedal at the floor from one that is only
    /// partly pressed. The lower bound of [`PEDAL_FULL`] limits what a wrong
    /// measurement does.
    pub fn with_full_from(&self, pins: &Accelerator, switches: &Switches) -> Option<Self> {
        if switches.is_pedal_home() {
            return None;
        }
        let (signal, supply) = Self::signal(pins)?;
        let calibration = Self {
            full: Fraction::of(signal - supply * FULL_MARGIN, supply)?,
            ..*self
        };
        calibration.check().is_ok().then_some(calibration)
    }
}

impl Default for PedalCalibration {
    fn default() -> Self {
        Self {
            rest: PEDAL_REST.default,
            full: PEDAL_FULL.default,
        }
    }
}

/// Finds an accelerator whose signals or supply are outside their limits for
/// [`ACCELERATOR_FAULT_TIME`].
#[derive(Debug, Clone)]
pub struct AcceleratorCheck {
    implausible: Debounce,
}

impl AcceleratorCheck {
    pub const fn new() -> Self {
        Self {
            implausible: Debounce::new(false, ACCELERATOR_FAULT_TIME, Duration::ZERO),
        }
    }

    /// Whether the readings at the ADC pins, taken at `now`, confirm a fault.
    pub fn update(&mut self, now: Instant, pins: &Accelerator) -> bool {
        self.implausible.update(now, !pins.is_plausible())
    }
}

impl Default for AcceleratorCheck {
    fn default() -> Self {
        Self::new()
    }
}

/// Finds a home switch and an ACCEL 1 that contradict each other for
/// [`HOME_SWITCH_FAULT_TIME`]. It does not change the pedal position.
#[derive(Debug, Clone)]
pub struct HomeSwitchCheck {
    closed: Debounce,
    open: Debounce,
}

impl HomeSwitchCheck {
    pub const fn new() -> Self {
        let check = Debounce::new(false, HOME_SWITCH_FAULT_TIME, Duration::ZERO);
        Self {
            closed: check,
            open: check,
        }
    }

    /// The faults that the readings at `now` confirm. Implausible readings say
    /// nothing about the switch, and have a fault of their own.
    pub fn update(
        &mut self,
        now: Instant,
        pins: &Accelerator,
        switches: &Switches,
        calibration: &PedalCalibration,
    ) -> Faults {
        let plausible = pins.is_plausible();
        let home = switches.is_pedal_home();
        let closed = plausible && home && !pins.is_below_released_limit();
        let open = plausible && !home && calibration.is_at_rest(pins);

        let mut faults = Faults::new();
        faults.raise_if(Fault::PedalHomeClosed, self.closed.update(now, closed));
        faults.raise_if(Fault::PedalHomeOpen, self.open.update(now, open));
        faults
    }
}

impl Default for HomeSwitchCheck {
    fn default() -> Self {
        Self::new()
    }
}

/// Finds brake switches that disagree. It does not change the brake state,
/// which is [`Switches::is_brake_applied`] with or without the fault.
#[derive(Debug, Clone, Default)]
pub struct BrakeCheck {
    /// Runs while the switches disagree.
    disagreement: Option<Timeout>,
}

impl BrakeCheck {
    pub const fn new() -> Self {
        Self { disagreement: None }
    }

    /// Whether the switches have disagreed for `time` at `now`. Brake switch 2
    /// has its feed behind the EV relay, so the two are compared only while
    /// `ev_relay` is on.
    pub fn update(
        &mut self,
        now: Instant,
        switches: &Switches,
        ev_relay: bool,
        time: Duration,
    ) -> bool {
        if !ev_relay || switches.brake1 == switches.brake2 {
            self.disagreement = None;
            return false;
        }
        self.disagreement
            .get_or_insert(Timeout::started(now, time))
            .is_expired(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecu_core::Millivolts;
    use proptest::prelude::*;

    const DEFAULT_TIME: Duration = BRAKE_DISAGREEMENT_TIME.default;

    const fn hundredths(hundredths: u16) -> Fraction {
        Fraction::from_hundredths_of_percent(hundredths)
    }

    /// The readings at the pins for voltages at the sensor.
    fn sensor(signal1: u32, signal2: u32, supply: u32) -> Accelerator {
        Accelerator {
            signal1: Millivolts::new(signal1),
            signal2: Millivolts::new(signal2),
            supply: Millivolts::new(supply),
        }
        .at_pins()
    }

    /// A healthy sensor with ACCEL 1 at `percent` of the supply.
    fn pedal(percent: u32, supply: u32) -> Accelerator {
        let signal1 = supply * percent / 100;
        sensor(signal1, supply - signal1, supply)
    }

    const CALIBRATION: PedalCalibration = PedalCalibration {
        rest: Fraction::from_percent(10),
        full: Fraction::from_percent(90),
    };

    #[test]
    fn a_healthy_pedal_across_its_range() {
        for supply in [4_500, 5_000, 5_500] {
            for percent in 10..=90 {
                let position = CALIBRATION.position(&pedal(percent, supply)).unwrap();
                let expected = hundredths(u16::try_from((percent - 10) * 125).unwrap());
                // The pins read whole millivolts.
                assert!(
                    position.abs_diff(expected) <= hundredths(5),
                    "{position:?} at {percent} % of {supply} mV"
                );
            }
        }
    }

    #[test]
    fn the_position_stops_at_rest_and_at_full() {
        for percent in [5, 8, 10] {
            assert_eq!(
                CALIBRATION.position(&pedal(percent, 5_000)),
                Some(Fraction::ZERO)
            );
        }
        for percent in [91, 95] {
            assert_eq!(
                CALIBRATION.position(&pedal(percent, 5_000)),
                Some(Fraction::ONE)
            );
        }
    }

    /// The angles planned on the `accelerator` wiki page.
    #[test]
    fn the_default_calibration_is_the_planned_mount() {
        let calibration = PedalCalibration::default();

        assert_eq!(
            calibration.position(&sensor(680, 4_320, 5_000)),
            Some(Fraction::ZERO)
        );
        assert_eq!(
            calibration.position(&sensor(4_140, 860, 5_000)),
            Some(Fraction::ONE)
        );
    }

    #[test]
    fn the_lower_of_the_two_signals_counts() {
        // ACCEL 1 says 50 %, and ACCEL 2 says 45 % or 55 % of the supply.
        let at_45 = CALIBRATION.position(&sensor(2_500, 2_750, 5_000));
        let at_55 = CALIBRATION.position(&sensor(2_500, 2_250, 5_000));

        assert_eq!(at_45, Some(hundredths(4_375)));
        assert_eq!(at_55, Some(Fraction::from_percent(50)));
    }

    /// Each electrical fault the checks can find.
    fn electrical_faults() -> [(&'static str, Accelerator); 10] {
        [
            ("ACCEL 1 open", sensor(0, 4_500, 5_000)),
            ("ACCEL 2 open", sensor(500, 0, 5_000)),
            ("supply open", sensor(0, 0, 0)),
            ("ACCEL 1 shorted to the supply", sensor(5_000, 4_500, 5_000)),
            ("ACCEL 2 shorted to the supply", sensor(500, 5_000, 5_000)),
            ("shorted together", sensor(1_500, 1_500, 5_000)),
            ("sum too high", sensor(2_500, 3_050, 5_000)),
            ("sum too low", sensor(2_500, 1_950, 5_000)),
            ("supply too low", pedal(50, 4_400)),
            ("supply too high", pedal(50, 5_600)),
        ]
    }

    #[test]
    fn each_electrical_fault_gives_no_position() {
        for (fault, pins) in electrical_faults() {
            assert_eq!(CALIBRATION.position(&pins), None, "{fault}");
        }
    }

    /// Feeds `pins` every 10 ms from `from` to `to` inclusive, and gives the
    /// last answer.
    fn hold(check: &mut AcceleratorCheck, from: u32, to: u32, pins: &Accelerator) -> bool {
        let mut fault = false;
        for now in (from..=to).step_by(10) {
            fault = check.update(Instant::from_millis(now), pins);
        }
        fault
    }

    #[test]
    fn each_electrical_fault_is_confirmed_after_100_ms() {
        for (fault, pins) in electrical_faults() {
            let mut check = AcceleratorCheck::new();
            assert!(!hold(&mut check, 0, 90, &pins), "{fault}");
            assert!(hold(&mut check, 100, 100, &pins), "{fault}");
        }
    }

    #[test]
    fn a_healthy_or_briefly_faulty_accelerator_is_no_fault() {
        let open = sensor(0, 4_500, 5_000);
        let mut check = AcceleratorCheck::new();
        assert!(!hold(&mut check, 0, 990, &pedal(50, 5_000)));
        assert!(!hold(&mut check, 1_000, 1_090, &open));
        assert!(!hold(&mut check, 1_100, 1_100, &pedal(50, 5_000)));
        assert!(!hold(&mut check, 1_110, 1_200, &open));
    }

    #[test]
    fn each_position_outside_its_bounds_is_refused() {
        // In 0.01 % of the supply: rest, full, and the parameter refused.
        for (rest, full, refused) in [
            (500, 9_500, None),
            (2_000, 5_000, None),
            (499, 9_000, Some(PEDAL_REST.name)),
            (2_001, 9_000, Some(PEDAL_REST.name)),
            (1_000, 4_999, Some(PEDAL_FULL.name)),
            (1_000, 9_501, Some(PEDAL_FULL.name)),
            // The two positions swapped.
            (9_000, 1_000, Some(PEDAL_REST.name)),
        ] {
            let calibration = PedalCalibration {
                rest: hundredths(rest),
                full: hundredths(full),
            };
            assert_eq!(
                calibration.check().err().map(|error| error.parameter),
                refused,
                "{rest} to {full}"
            );
        }
        assert_eq!(PedalCalibration::default().check(), Ok(()));
    }

    proptest! {
        /// Whatever the readings and the accepted calibration are. The supervisor
        /// takes the pedal position from ACCEL 1.
        #[test]
        fn the_position_is_never_above_that_of_accel_1(
            [signal1, signal2, supply] in prop_oneof![
                any::<[u32; 3]>(),
                [0..3_300u32, 0..3_300u32, 2_250..2_751u32],
            ],
            rest in 500..=2_000u16,
            full in 5_000..=9_500u16,
        ) {
            let calibration = PedalCalibration {
                rest: hundredths(rest),
                full: hundredths(full),
            };
            prop_assert_eq!(calibration.check(), Ok(()));
            let pins = Accelerator {
                signal1: Millivolts::new(signal1),
                signal2: Millivolts::new(signal2),
                supply: Millivolts::new(supply),
            };
            if let Some(position) = calibration.position(&pins) {
                prop_assert!(position <= Fraction::ONE);
                let sensor = pins.at_sensor();
                if sensor.signal1 <= sensor.supply * calibration.rest {
                    prop_assert_eq!(position, Fraction::ZERO);
                }
                if sensor.signal1 < sensor.supply * calibration.full {
                    prop_assert!(position < Fraction::ONE);
                }
            }
        }
    }

    fn home_switch(closed: bool) -> Switches {
        Switches {
            pedal_home: !closed,
            ..Switches::default()
        }
    }

    /// The faults of readings that are held for `millis`, with the home switch
    /// closed or open.
    fn home_faults(millis: u32, pins: &Accelerator, closed: bool) -> Faults {
        let mut check = HomeSwitchCheck::new();
        let mut faults = Faults::new();
        for now in (0..=millis).step_by(10) {
            let now = Instant::from_millis(now);
            faults = check.update(now, pins, &home_switch(closed), &CALIBRATION);
        }
        faults
    }

    /// A lever that has moved on the shaft, signals that are shorted together,
    /// and a switch whose wire is shorted to ground with the pedal pressed.
    #[test]
    fn a_closed_switch_with_a_high_signal_is_a_fault_after_1_s() {
        for pins in [
            pedal(20, 5_000),
            sensor(2_500, 2_500, 5_000),
            pedal(90, 5_000),
        ] {
            assert_eq!(home_faults(990, &pins, true), Faults::new());
            assert_eq!(
                home_faults(1_000, &pins, true),
                Faults::only(Fault::PedalHomeClosed)
            );
            assert_eq!(home_faults(2_000, &pins, false), Faults::new());
        }
    }

    /// The switch opens after 1° of the lever or more, which is 0.9 % of the
    /// supply.
    #[test]
    fn an_open_switch_at_the_rest_position_is_a_fault_after_1_s() {
        for signal1 in [400, 500, 520] {
            let pins = sensor(signal1, 5_000 - signal1, 5_000);
            assert_eq!(home_faults(990, &pins, false), Faults::new());
            assert_eq!(
                home_faults(1_000, &pins, false),
                Faults::only(Fault::PedalHomeOpen)
            );
            assert_eq!(home_faults(2_000, &pins, true), Faults::new());
        }
        let pressed = sensor(544, 4_456, 5_000);
        assert_eq!(home_faults(2_000, &pressed, false), Faults::new());
    }

    #[test]
    fn implausible_readings_are_no_fault_of_the_home_switch() {
        for (fault, pins) in electrical_faults() {
            for closed in [true, false] {
                let faults = home_faults(2_000, &pins, closed);
                assert_eq!(faults, Faults::new(), "{fault}");
            }
        }
    }

    #[test]
    fn a_rest_position_is_taken_only_with_the_switch_closed() {
        let at_14 = pedal(14, 5_000);
        let calibration = CALIBRATION
            .with_rest_from(&at_14, &home_switch(true))
            .unwrap();
        assert!(calibration.rest.abs_diff(Fraction::from_percent(14)) <= hundredths(2));
        assert_eq!(calibration.full, CALIBRATION.full);

        let refused = CALIBRATION.with_rest_from(&at_14, &home_switch(false));
        assert_eq!(refused, None);
    }

    /// The supervisor would never take the pedal as released at such a position.
    #[test]
    fn a_rest_position_that_is_not_accepted_is_not_taken() {
        let home = home_switch(true);
        for pins in [pedal(21, 5_000), sensor(2_500, 2_500, 5_000)] {
            assert_eq!(CALIBRATION.with_rest_from(&pins, &home), None);
        }
        for (fault, pins) in electrical_faults() {
            assert_eq!(CALIBRATION.with_rest_from(&pins, &home), None, "{fault}");
        }
    }

    #[test]
    fn a_full_position_is_taken_only_with_the_switch_open() {
        let at_84 = pedal(84, 5_000);
        let calibration = CALIBRATION
            .with_full_from(&at_84, &home_switch(false))
            .unwrap();
        assert!(calibration.full.abs_diff(Fraction::from_percent(83)) <= hundredths(2));
        assert_eq!(calibration.rest, CALIBRATION.rest);

        let refused = CALIBRATION.with_full_from(&at_84, &home_switch(true));
        assert_eq!(refused, None);
    }

    /// A pedal that is only pressed a little would give full torque for a small
    /// movement.
    #[test]
    fn a_full_position_that_is_not_accepted_is_not_taken() {
        let pressed = home_switch(false);
        for percent in [14, 30, 50] {
            let pins = pedal(percent, 5_000);
            assert_eq!(CALIBRATION.with_full_from(&pins, &pressed), None);
        }
        for (fault, pins) in electrical_faults() {
            let refused = CALIBRATION.with_full_from(&pins, &pressed);
            assert_eq!(refused, None, "{fault}");
        }
    }

    proptest! {
        /// Also when the two signals do not agree exactly.
        #[test]
        fn a_pedal_at_its_measured_full_position_gives_all_its_travel(
            signal1 in 0..=5_000u32,
            difference in -500..=500i32,
            supply in 4_500..=5_500u32,
        ) {
            let signal2 = supply.saturating_sub(signal1).saturating_add_signed(difference);
            let pins = sensor(signal1, signal2, supply);
            if let Some(calibration) = CALIBRATION.with_full_from(&pins, &home_switch(false)) {
                prop_assert_eq!(calibration.check(), Ok(()));
                prop_assert_eq!(calibration.position(&pins), Some(Fraction::ONE));
            }
        }
    }

    fn brake(brake1: bool, brake2: bool) -> Switches {
        Switches {
            brake1,
            brake2,
            ..Switches::default()
        }
    }

    #[test]
    fn either_switch_applies_the_brake() {
        assert!(!brake(false, false).is_brake_applied());
        assert!(brake(true, false).is_brake_applied());
        assert!(brake(false, true).is_brake_applied());
        assert!(brake(true, true).is_brake_applied());
    }

    /// The first time in ms at which the check finds the fault, with a step
    /// every 10 ms until `end`.
    fn found_at(end: u32, time: Duration, inputs: impl Fn(u32) -> (Switches, bool)) -> Option<u32> {
        let mut check = BrakeCheck::new();
        (0..=end).step_by(10).find(|&now| {
            let (switches, ev_relay) = inputs(now);
            check.update(Instant::from_millis(now), &switches, ev_relay, time)
        })
    }

    #[test]
    fn switches_that_disagree_are_found_after_the_time() {
        for switches in [brake(true, false), brake(false, true)] {
            for time in [DEFAULT_TIME, Duration::from_millis(200)] {
                assert_eq!(
                    found_at(2_000, time, |_| (switches, true)),
                    Some(time.as_millis())
                );
            }
        }
    }

    #[test]
    fn switches_that_agree_are_no_fault() {
        for switches in [brake(false, false), brake(true, true)] {
            assert_eq!(found_at(2_000, DEFAULT_TIME, |_| (switches, true)), None);
        }
    }

    /// Each press closes one switch 500 ms before the other.
    #[test]
    fn a_short_disagreement_starts_over() {
        let pressing = |now| (brake(true, now % 1_000 >= 500), true);
        assert_eq!(found_at(5_000, DEFAULT_TIME, pressing), None);
    }

    #[test]
    fn the_switches_are_compared_only_while_the_ev_relay_is_on() {
        let without_feed = brake(true, false);
        assert_eq!(
            found_at(5_000, DEFAULT_TIME, |_| (without_feed, false)),
            None
        );
        // The time starts when the relay closes.
        assert_eq!(
            found_at(5_000, DEFAULT_TIME, |now| (without_feed, now >= 3_000)),
            Some(4_000)
        );
    }
}
