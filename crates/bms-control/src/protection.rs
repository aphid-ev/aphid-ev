//! The protection of the cells: when the BMS asks the VCM to open the
//! contactors, and when it opens them itself.
//!
//! Every limit but one gives the VCM the time to reduce the current first,
//! because a contactor wears when it opens under load. Only a short circuit
//! opens the contactors at once.
//!
//! Safety-relevant: this is the last protection of the cells. It compares
//! each measurement with a fixed value, and uses neither the state of charge
//! nor the way the current limits are calculated. The `safety` wiki page has
//! the rules under "Cell protection".

use aphid_can::{Celsius, OpenReason};
use ecu_core::{
    Bounds, Debounce, Duration, Fraction, Instant, Milliamperes, Millivolts, OutOfBounds,
};

use crate::limits::{CurrentLimits, celsius};
use crate::measurements::{Freshness, Measurements};

/// How long the string current is above [`ProtectionConfig::trip_current`]
/// before the BMS trips.
pub const CURRENT_TRIP_DELAY: Duration = Duration::from_millis(100);
/// How far the current may be above the reported limit, as a part of the
/// limit and as a current. The limit of a full pack is zero, so a part of it
/// is not enough.
pub const LIMIT_TOLERANCE: Fraction = Fraction::from_percent(110);
pub const LIMIT_MARGIN: Milliamperes = Milliamperes::new(5_000);
/// How much the current may be above that, added up over time in mA·ms, before
/// the BMS makes an open request: 50 A·s. The current is there for 1 s with
/// 50 A too much, for 10 s with 5 A and for 0.2 s with 245 A.
pub const OVERSHOOT_LIMIT: u64 = 50 * 1_000 * 1_000;
/// How long a charge current above [`LIMIT_MARGIN`] flows before the battery
/// counts as charging.
pub const CHARGING_DELAY: Duration = Duration::from_secs(1);
/// How long the VCM has to open the contactors after an open request. The VCM
/// waits for up to 1 s until the current has fallen, and the rest is for the
/// messages.
pub const OPEN_TIMEOUT: Duration = Duration::from_millis(1_500);

// The defaults are the ends of the bounds, so a parameter can only make the
// protection act earlier.

/// The BMS makes an open request above this cell voltage.
pub const OPEN_VOLTAGE_HIGH: Bounds<Millivolts> = Bounds {
    name: "highest cell voltage of the open request",
    min: Millivolts::new(4_000),
    max: Millivolts::new(4_150),
    default: Millivolts::new(4_150),
};
/// The BMS makes an open request below this cell voltage.
pub const OPEN_VOLTAGE_LOW: Bounds<Millivolts> = Bounds {
    name: "lowest cell voltage of the open request",
    min: Millivolts::new(3_000),
    max: Millivolts::new(3_300),
    default: Millivolts::new(3_000),
};
pub const DISCHARGE_TEMPERATURE_LOW: Bounds<Celsius> = Bounds {
    name: "lowest temperature for discharge",
    min: celsius(-20),
    max: celsius(0),
    default: celsius(-20),
};
pub const DISCHARGE_TEMPERATURE_HIGH: Bounds<Celsius> = Bounds {
    name: "highest temperature for discharge",
    min: celsius(45),
    max: celsius(55),
    default: celsius(55),
};
pub const CHARGE_TEMPERATURE_LOW: Bounds<Celsius> = Bounds {
    name: "lowest temperature for charge",
    min: celsius(0),
    max: celsius(10),
    default: celsius(0),
};
pub const CHARGE_TEMPERATURE_HIGH: Bounds<Celsius> = Bounds {
    name: "highest temperature for charge",
    min: celsius(35),
    max: celsius(45),
    default: celsius(45),
};
/// The BMS trips above this current. The lower bound is above the 280 A of
/// the open request at the largest discharge limit.
pub const TRIP_CURRENT: Bounds<Milliamperes> = Bounds {
    name: "current of the trip",
    min: Milliamperes::new(300_000),
    max: Milliamperes::new(350_000),
    default: Milliamperes::new(350_000),
};

/// The temperatures that the cells may have. Both ends are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AllowedTemperatures {
    pub low: Celsius,
    pub high: Celsius,
}

impl AllowedTemperatures {
    /// The reason for an open request with these sensors.
    fn violation(&self, coldest: Celsius, warmest: Celsius) -> Option<OpenReason> {
        if warmest > self.high {
            Some(OpenReason::TemperatureHigh)
        } else if coldest < self.low {
            Some(OpenReason::TemperatureLow)
        } else {
            None
        }
    }
}

/// The parameters of the cell protection.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProtectionConfig {
    pub open_voltage_high: Millivolts,
    pub open_voltage_low: Millivolts,
    pub discharge_temperatures: AllowedTemperatures,
    pub charge_temperatures: AllowedTemperatures,
    /// In either direction.
    pub trip_current: Milliamperes,
}

impl ProtectionConfig {
    /// Checks every parameter against its bounds.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        OPEN_VOLTAGE_HIGH.check(self.open_voltage_high)?;
        OPEN_VOLTAGE_LOW.check(self.open_voltage_low)?;
        DISCHARGE_TEMPERATURE_LOW.check(self.discharge_temperatures.low)?;
        DISCHARGE_TEMPERATURE_HIGH.check(self.discharge_temperatures.high)?;
        CHARGE_TEMPERATURE_LOW.check(self.charge_temperatures.low)?;
        CHARGE_TEMPERATURE_HIGH.check(self.charge_temperatures.high)?;
        TRIP_CURRENT.check(self.trip_current)?;
        Ok(())
    }
}

impl Default for ProtectionConfig {
    fn default() -> Self {
        Self {
            open_voltage_high: OPEN_VOLTAGE_HIGH.default,
            open_voltage_low: OPEN_VOLTAGE_LOW.default,
            discharge_temperatures: AllowedTemperatures {
                low: DISCHARGE_TEMPERATURE_LOW.default,
                high: DISCHARGE_TEMPERATURE_HIGH.default,
            },
            charge_temperatures: AllowedTemperatures {
                low: CHARGE_TEMPERATURE_LOW.default,
                high: CHARGE_TEMPERATURE_HIGH.default,
            },
            trip_current: TRIP_CURRENT.default,
        }
    }
}

/// What the measurements of one step ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    /// The current is above [`ProtectionConfig::trip_current`].
    pub short_circuit: bool,
    /// The VCM has to open the contactors.
    pub open_request: Option<OpenReason>,
    /// The open request is older than [`OPEN_TIMEOUT`].
    pub overdue: bool,
}

/// Adds up how far the current is above what is allowed, and takes away again
/// how far it is below. It finds a VCM that does not keep to the limit, also
/// when the current goes up and down. It is no model of the temperature of the
/// cells or the fuse.
#[derive(Debug, Clone)]
struct Overshoot {
    /// In mA·ms, at most [`OVERSHOOT_LIMIT`].
    sum: u64,
    updated: Option<Instant>,
}

impl Overshoot {
    const fn new() -> Self {
        Self {
            sum: 0,
            updated: None,
        }
    }

    /// Takes the mean current since the last step as the part above what is
    /// allowed, negative below it.
    fn update(&mut self, now: Instant, excess: Milliamperes) {
        let elapsed = now - self.updated.unwrap_or(now);
        self.updated = Some(now);
        // At most 2^31 times 2^32, so it fits.
        let added = i64::from(excess.get()) * i64::from(elapsed.as_millis());
        // Stops at zero.
        self.sum = self.sum.saturating_add_signed(added).min(OVERSHOOT_LIMIT);
    }

    /// Stays until the current is allowed again.
    const fn is_too_much(&self) -> bool {
        self.sum == OVERSHOOT_LIMIT
    }
}

/// Compares the measurements with the limits of the cells.
#[derive(Debug, Clone)]
pub struct Protection {
    short_circuit: Debounce,
    overshoot: Overshoot,
    charging: Debounce,
    request: Option<OpenReason>,
    overdue: Debounce,
}

impl Protection {
    pub const fn new() -> Self {
        Self {
            short_circuit: Debounce::new(false, CURRENT_TRIP_DELAY, Duration::ZERO),
            overshoot: Overshoot::new(),
            charging: Debounce::new(false, CHARGING_DELAY, Duration::ZERO),
            request: None,
            overdue: Debounce::new(false, OPEN_TIMEOUT, Duration::ZERO),
        }
    }

    /// Runs one step at `now`. `reported` has the limits that the VCM got
    /// last. `open` says that every output is open.
    ///
    /// A value counts until it is invalid. An open request holds with its
    /// first reason until the outputs are open. Otherwise it would come and
    /// go, because the voltage of a cell recovers when the current falls.
    pub fn step(
        &mut self,
        now: Instant,
        measurements: &Measurements,
        reported: &CurrentLimits,
        open: bool,
        config: &ProtectionConfig,
    ) -> Verdict {
        let discharge = measurements
            .current(now)
            .last()
            .unwrap_or(Milliamperes::ZERO);
        let charge = Milliamperes::ZERO - discharge;
        let excess = |current: Milliamperes, limit: Milliamperes| {
            current - (limit * LIMIT_TOLERANCE + LIMIT_MARGIN)
        };
        let short_circuit = self
            .short_circuit
            .update(now, discharge.max(charge) > config.trip_current);
        self.overshoot.update(
            now,
            excess(discharge, reported.discharge()).max(excess(charge, reported.charge())),
        );
        self.charging.update(now, charge > LIMIT_MARGIN);

        let cause = self.open_cause(now, measurements, config);
        self.request = self.request.filter(|_| !open).or(cause);

        Verdict {
            short_circuit,
            open_request: self.request,
            overdue: self.overdue.update(now, self.request.is_some()),
        }
    }

    fn open_cause(
        &self,
        now: Instant,
        measurements: &Measurements,
        config: &ProtectionConfig,
    ) -> Option<OpenReason> {
        if let Some((lowest, highest)) = measurements.voltage_range(now) {
            if Millivolts::from(highest) > config.open_voltage_high {
                return Some(OpenReason::CellVoltageHigh);
            }
            if Millivolts::from(lowest) < config.open_voltage_low {
                return Some(OpenReason::CellVoltageLow);
            }
        }
        let allowed = if self.charging.output() {
            &config.charge_temperatures
        } else {
            &config.discharge_temperatures
        };
        let temperature = measurements
            .temperature_range(now)
            .and_then(|(coldest, warmest)| allowed.violation(coldest, warmest));
        if temperature.is_some() {
            temperature
        } else if self.overshoot.is_too_much() {
            Some(OpenReason::CurrentHigh)
        } else if measurements.freshness(now) == Freshness::Invalid {
            Some(OpenReason::MeasurementLost)
        } else {
            None
        }
    }
}

impl Default for Protection {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{BOARDS, BoardReading, CELLS_PER_BOARD, CellReading, SENSORS_PER_BOARD};
    use crate::limits::LimitConfig;
    use crate::measurements::{CellSample, Measured, PackSample};
    use aphid_can::CellVoltage;

    const QUIET: Verdict = Verdict {
        short_circuit: false,
        open_request: None,
        overdue: false,
    };

    /// What a pack measures in one step. One cell and one sensor of the last
    /// board have the values here, and the others are in the middle.
    #[derive(Debug, Clone, Copy)]
    struct Pack {
        millivolts: u16,
        degrees: i8,
        milliamperes: i32,
    }

    const REST: Pack = Pack {
        millivolts: 3_700,
        degrees: 20,
        milliamperes: 0,
    };

    fn cell(millivolts: u16) -> Pack {
        Pack { millivolts, ..REST }
    }

    fn sensor(degrees: i8, milliamperes: i32) -> Pack {
        Pack {
            degrees,
            milliamperes,
            ..REST
        }
    }

    fn current(milliamperes: i32) -> Pack {
        Pack {
            milliamperes,
            ..REST
        }
    }

    impl Pack {
        fn boards(self) -> [BoardReading; BOARDS] {
            let mut voltages = [[CellVoltage::from_millivolts(3_700).unwrap(); CELLS_PER_BOARD]; 6];
            voltages[5][7] = CellVoltage::from_millivolts(self.millivolts).unwrap();
            let mut temperatures = [[celsius(20); SENSORS_PER_BOARD]; BOARDS];
            temperatures[5][1] = celsius(self.degrees);

            std::array::from_fn(|board| BoardReading {
                cells: Some(CellReading {
                    converted: Instant::ZERO,
                    voltages: voltages[board],
                }),
                temperatures: Some(temperatures[board]),
            })
        }
    }

    /// Runs the protection every 10 ms with the contactors closed.
    struct Bench {
        now: Instant,
        measurements: Measurements,
        reported: CurrentLimits,
        protection: Protection,
        open: bool,
    }

    impl Bench {
        /// A pack that reports the full limits, 250 A and 100 A, or zero.
        fn new(full: bool) -> Self {
            let now = Instant::from_millis(u32::MAX - 500);
            let mut reported = CurrentLimits::new(now - Duration::from_secs(10));
            if full {
                let cell = CellVoltage::from_millivolts(3_700).unwrap();
                let sample = PackSample {
                    boards: [CellSample {
                        lowest: cell,
                        highest: cell,
                        current: Milliamperes::ZERO,
                    }; BOARDS],
                    coldest: celsius(20),
                    warmest: celsius(20),
                };
                reported.step(now, Measured::Valid(sample), &LimitConfig::default());
            }
            let mut bench = Self {
                now,
                measurements: Measurements::new(),
                reported,
                protection: Protection::new(),
                open: false,
            };
            // Closed since a moment without any request.
            bench.open = true;
            assert_eq!(bench.step(REST), QUIET);
            bench.open = false;
            bench
        }

        fn step(&mut self, pack: Pack) -> Verdict {
            self.now = self.now + Duration::from_millis(10);
            self.measurements.update_boards(self.now, &pack.boards());
            let current = Milliamperes::new(pack.milliamperes);
            self.measurements.update_current(self.now, Some(current));
            self.check()
        }

        fn silent(&mut self) -> Verdict {
            self.now = self.now + Duration::from_millis(10);
            self.check()
        }

        fn check(&mut self) -> Verdict {
            self.protection.step(
                self.now,
                &self.measurements,
                &self.reported,
                self.open,
                &ProtectionConfig::default(),
            )
        }

        /// How long `pack` is there before `wanted`, or `None` when that is
        /// more than 3 s.
        fn millis_until(&mut self, pack: Pack, wanted: impl Fn(Verdict) -> bool) -> Option<u32> {
            (0..=300)
                .find(|_| wanted(self.step(pack)))
                .map(|steps| steps * 10)
        }
    }

    /// After how many milliseconds the open request comes, and its reason.
    fn request(full: bool, pack: Pack) -> Option<(u32, OpenReason)> {
        let mut bench = Bench::new(full);
        let millis = bench.millis_until(pack, |verdict| verdict.open_request.is_some())?;
        bench.protection.request.map(|reason| (millis, reason))
    }

    /// After how many milliseconds `pack` counts as a short circuit.
    fn short_circuit(pack: Pack) -> Option<u32> {
        Bench::new(true).millis_until(pack, |verdict| verdict.short_circuit)
    }

    #[test]
    fn a_cell_voltage_outside_the_limits_makes_a_request() {
        for (millivolts, expected) in [
            (4_150, None),
            (4_151, Some((0, OpenReason::CellVoltageHigh))),
            (3_000, None),
            (2_999, Some((0, OpenReason::CellVoltageLow))),
        ] {
            assert_eq!(request(true, cell(millivolts)), expected, "{millivolts}");
        }
    }

    #[test]
    fn a_temperature_outside_the_limits_for_discharge_makes_a_request() {
        for milliamperes in [0, 100_000] {
            for (degrees, expected) in [
                (55, None),
                (56, Some((0, OpenReason::TemperatureHigh))),
                (-20, None),
                (-21, Some((0, OpenReason::TemperatureLow))),
            ] {
                let pack = sensor(degrees, milliamperes);
                assert_eq!(request(true, pack), expected, "{pack:?}");
            }
        }
    }

    #[test]
    fn a_temperature_outside_the_limits_for_charge_makes_a_request() {
        for (degrees, expected) in [
            (45, None),
            (46, Some((1_000, OpenReason::TemperatureHigh))),
            (0, None),
            (-1, Some((1_000, OpenReason::TemperatureLow))),
        ] {
            let pack = sensor(degrees, -12_000);
            assert_eq!(request(true, pack), expected, "{pack:?}");
        }

        // The battery has charged for longer than the delay.
        let mut bench = Bench::new(true);
        for _ in 0..200 {
            assert_eq!(bench.step(sensor(45, -12_000)), QUIET);
        }
        let verdict = bench.step(sensor(46, -12_000));
        assert_eq!(verdict.open_request, Some(OpenReason::TemperatureHigh));
    }

    /// A little regeneration, or noise around zero, is not a charge.
    #[test]
    fn a_cold_pack_can_drive() {
        for (full, milliamperes) in [(false, -5_000), (false, 0), (true, 100_000)] {
            assert_eq!(request(full, sensor(-10, milliamperes)), None);
        }
    }

    /// The limits with their margin are 280 A and 115 A, or 5 A for a full
    /// pack that is charged. The first step already counts.
    #[test]
    fn the_request_comes_earlier_the_further_the_current_is_above_the_limit() {
        for (above, millis) in [
            (20_000, 2_490),
            (50_000, 990),
            (60_000, 830),
            (100_000, 490),
            (245_000, 200),
        ] {
            let expected = Some((millis, OpenReason::CurrentHigh));
            assert_eq!(request(false, current(5_000 + above)), expected, "{above}");
            assert_eq!(request(false, current(-5_000 - above)), expected, "{above}");
            assert_eq!(
                request(true, current(-115_000 - above)),
                expected,
                "{above}"
            );
        }
        let expected = Some((990, OpenReason::CurrentHigh));
        assert_eq!(request(true, current(330_000)), expected);
    }

    /// 1 A above the margin lasts for 50 s, and the margin itself for ever.
    #[test]
    fn a_small_overshoot_is_allowed_for_longer() {
        for (full, allowed) in [
            (true, 280_000),
            (true, -115_000),
            (false, 5_000),
            (false, -5_000),
        ] {
            let steps_until = |milliamperes| {
                let mut bench = Bench::new(full);
                (1..=20_000).find(|_| bench.step(current(milliamperes)) != QUIET)
            };
            assert_eq!(steps_until(allowed), None, "{allowed}");
            let above = allowed + allowed.signum() * 1_000;
            assert_eq!(steps_until(above), Some(5_000), "{allowed}");
        }
    }

    /// Half of the time 40 A above the margin and half of it below, by less in
    /// the first case and by more in the second one.
    #[test]
    fn a_pulsing_current_counts_with_its_mean() {
        for (low, found) in [(-20_000, true), (-60_000, false)] {
            let mut bench = Bench::new(true);
            let request = (0..2_000).find_map(|step| {
                let above = if step % 20 < 10 { 40_000 } else { low };
                bench.step(current(280_000 + above)).open_request
            });
            assert_eq!(request, found.then_some(OpenReason::CurrentHigh), "{low}");
        }
    }

    /// The same overshoot in steps of another length.
    #[test]
    fn the_overshoot_does_not_depend_on_the_period() {
        for period in [1, 5, 10, 50] {
            let mut overshoot = Overshoot::new();
            // The clock wraps on the way.
            let start = Instant::from_millis(u32::MAX - 300);
            overshoot.update(start, Milliamperes::ZERO);
            let millis = (period..=2_000).step_by(period as usize).find(|&millis| {
                let now = start + Duration::from_millis(millis);
                overshoot.update(now, Milliamperes::new(50_000));
                overshoot.is_too_much()
            });
            assert_eq!(millis, Some(1_000), "{period}");
        }
    }

    #[test]
    fn an_extreme_current_does_not_overflow_the_overshoot() {
        let mut overshoot = Overshoot::new();
        for excess in [i32::MIN, i32::MAX, i32::MIN] {
            overshoot.update(Instant::from_millis(0), Milliamperes::new(excess));
            overshoot.update(Instant::from_millis(u32::MAX), Milliamperes::new(excess));
            assert_eq!(overshoot.is_too_much(), excess > 0);
        }
    }

    /// The limit drops from 250 A to zero at once. The VCM has 100 ms until the
    /// current starts to fall and 200 ms more until it is gone, but not twice
    /// as long.
    #[test]
    fn a_limit_that_drops_to_zero_leaves_time_for_the_current_to_follow() {
        let request = |delay: i32, fall: i32| {
            let mut bench = Bench::new(false);
            (1..=200).find_map(|step| {
                let gone = (step * 10 - delay).clamp(0, fall);
                let milliamperes = 250_000 - 250_000 / fall * gone;
                bench.step(current(milliamperes)).open_request
            })
        };
        assert_eq!(request(100, 200), None);
        assert_eq!(request(200, 400), Some(OpenReason::CurrentHigh));
    }

    /// The request ends with the current, and less is left for the next time.
    #[test]
    fn an_overshoot_fades_after_the_contactors_have_opened() {
        let high = Some(OpenReason::CurrentHigh);
        let mut bench = Bench::new(false);
        bench.millis_until(current(55_000), |verdict| verdict.open_request.is_some());
        assert_eq!(bench.step(REST).open_request, high);
        bench.open = true;
        assert_eq!(bench.step(REST), QUIET);
        bench.open = false;
        let again = bench.millis_until(current(55_000), |verdict| verdict.open_request == high);
        assert_eq!(again, Some(0));

        bench.open = true;
        // 5 A below the margin takes 50 A·s away in 10 s.
        for _ in 0..1_000 {
            bench.step(REST);
        }
        bench.open = false;
        let again = bench.millis_until(current(55_000), |verdict| verdict.open_request == high);
        assert_eq!(again, Some(990));
    }

    #[test]
    fn a_current_above_350_amperes_trips_after_100_ms() {
        for milliamperes in [350_000, -350_000] {
            assert_eq!(short_circuit(current(milliamperes)), None);
        }
        for milliamperes in [350_001, 576_000, i32::MAX, -350_001, i32::MIN] {
            let millis = short_circuit(current(milliamperes));
            assert_eq!(millis, Some(100), "{milliamperes}");
        }
    }

    /// The first reason stays, and then the present one counts.
    #[test]
    fn a_request_holds_until_the_outputs_are_open() {
        let low = Some(OpenReason::CellVoltageLow);
        let mut bench = Bench::new(true);
        assert_eq!(bench.step(cell(2_900)).open_request, low);
        // The cell recovers without the current.
        assert_eq!(bench.step(REST).open_request, low);
        assert_eq!(bench.step(cell(4_200)).open_request, low);

        bench.open = true;
        let high = Some(OpenReason::CellVoltageHigh);
        assert_eq!(bench.step(cell(4_200)).open_request, high);
        assert_eq!(bench.step(REST), QUIET);
    }

    #[test]
    fn a_request_is_overdue_after_1500_ms() {
        let mut bench = Bench::new(true);
        assert!(!bench.step(cell(4_200)).overdue);
        assert_eq!(
            bench.millis_until(REST, |verdict| verdict.overdue),
            Some(1_490)
        );

        bench.open = true;
        assert!(!bench.step(REST).overdue);
    }

    #[test]
    fn a_lost_measurement_makes_a_request_after_500_ms() {
        let mut bench = Bench::new(true);
        for _ in 0..49 {
            assert_eq!(bench.silent(), QUIET);
        }
        let lost = Some(OpenReason::MeasurementLost);
        assert_eq!(bench.silent().open_request, lost);
        assert!(!bench.silent().short_circuit);
    }

    /// Each of them alone, while the others go on.
    #[test]
    fn every_kind_of_measurement_can_be_lost() {
        let mut lost_cells = REST.boards();
        lost_cells[2].cells = None;
        let mut lost_sensors = REST.boards();
        lost_sensors[2].temperatures = None;
        let current = Some(Milliamperes::ZERO);

        for (boards, current) in [
            (lost_cells, current),
            (lost_sensors, current),
            (REST.boards(), None),
        ] {
            let mut bench = Bench::new(true);
            for step in 1..=50 {
                bench.now = bench.now + Duration::from_millis(10);
                bench.measurements.update_boards(bench.now, &boards);
                bench.measurements.update_current(bench.now, current);
                let expected = (step == 50).then_some(OpenReason::MeasurementLost);
                assert_eq!(bench.check().open_request, expected, "{step}");
            }
        }
    }

    /// However far a value is outside its limits, the VCM gets the time to
    /// reduce the current.
    #[test]
    fn only_the_current_is_a_short_circuit() {
        for pack in [cell(0), cell(5_000), sensor(-60, 0), sensor(120, 0)] {
            let mut bench = Bench::new(true);
            for step in 0..150 {
                let verdict = bench.step(pack);
                assert!(verdict.open_request.is_some());
                assert!(!verdict.overdue, "{step}");
                assert!(!verdict.short_circuit);
            }
            assert!(bench.step(pack).overdue);
        }
    }

    /// A shunt that stops in a short circuit.
    #[test]
    fn the_last_current_counts_until_it_is_invalid() {
        let mut bench = Bench::new(true);
        bench.step(current(400_000));
        for _ in 0..9 {
            assert!(!bench.silent().short_circuit);
        }
        assert!(bench.silent().short_circuit);
    }

    #[test]
    fn a_parameter_can_only_make_the_protection_act_earlier() {
        type Change = fn(&mut ProtectionConfig);
        let refused: [Change; 7] = [
            |config| config.open_voltage_high = Millivolts::new(4_151),
            |config| config.open_voltage_low = Millivolts::new(2_999),
            |config| config.discharge_temperatures.low = celsius(-21),
            |config| config.discharge_temperatures.high = celsius(56),
            |config| config.charge_temperatures.low = celsius(-1),
            |config| config.charge_temperatures.high = celsius(46),
            |config| config.trip_current = Milliamperes::new(350_001),
        ];
        for (index, change) in refused.into_iter().enumerate() {
            let mut config = ProtectionConfig::default();
            assert_eq!(config.check(), Ok(()));
            change(&mut config);
            assert!(config.check().is_err(), "{index}");
        }
    }
}
