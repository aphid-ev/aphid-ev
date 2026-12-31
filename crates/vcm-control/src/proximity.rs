//! The proximity pilot of the charge inlet, which tells whether a cable is
//! plugged in. The `vcm-electrical` wiki page has the circuit and the voltage
//! of each cable.

use ecu_core::{Debounce, Duration, Instant, Millivolts};

/// A cable is plugged in below this voltage at the ADC pin. The 13 A cable has
/// the highest voltage, 1.6 V and at most 1.7 V. An open pin reads about 3 V.
pub const CABLE_LIMIT: Millivolts = Millivolts::new(2_100);
/// How long the pin has to be open before the cable counts as removed.
pub const REMOVAL_TIME: Duration = Duration::from_millis(500);

/// Follows whether a charge cable is plugged in.
///
/// A cable counts from the first reading of it, and as removed only after
/// [`REMOVAL_TIME`]. A contact that flickers is therefore a cable.
#[derive(Debug, Clone)]
pub struct ProximityPilot {
    cable: Debounce,
}

impl ProximityPilot {
    /// Starts without a cable, until the first reading.
    pub const fn new() -> Self {
        Self {
            cable: Debounce::new(false, Duration::ZERO, REMOVAL_TIME),
        }
    }

    /// Feeds the voltage at the ADC pin at `now`, and returns whether a cable
    /// is plugged in.
    pub fn update(&mut self, now: Instant, pin: Millivolts) -> bool {
        self.cable.update(now, pin < CABLE_LIMIT)
    }
}

impl Default for ProximityPilot {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: u32 = 3_000;
    /// The cables of the wiki page, 13, 20, 32 and 63 A.
    const CABLES: [u32; 4] = [1_600, 1_100, 500, 250];

    fn update(pilot: &mut ProximityPilot, now: u32, millivolts: u32) -> bool {
        pilot.update(Instant::from_millis(now), Millivolts::new(millivolts))
    }

    /// The drop of the diode moves each voltage by 0.1 V with the temperature.
    #[test]
    fn every_cable_counts_from_the_first_reading() {
        for cable in CABLES {
            for millivolts in [cable - 100, cable, cable + 100] {
                let mut pilot = ProximityPilot::new();
                assert!(!update(&mut pilot, 0, OPEN));
                assert!(update(&mut pilot, 10, millivolts), "{millivolts} mV");
            }
        }
    }

    /// The FET in front of the pin passes less than 3 V when its threshold is
    /// high.
    #[test]
    fn an_open_pin_is_no_cable() {
        for millivolts in [2_500, OPEN, 3_300] {
            let mut pilot = ProximityPilot::new();
            for now in (0..2_000).step_by(10) {
                assert!(!update(&mut pilot, now, millivolts), "{millivolts} mV");
            }
        }
    }

    #[test]
    fn a_cable_is_removed_after_500_ms() {
        let mut pilot = ProximityPilot::new();
        update(&mut pilot, 0, 500);
        for now in (10..510).step_by(10) {
            assert!(update(&mut pilot, now, OPEN), "{now} ms");
        }
        assert!(!update(&mut pilot, 510, OPEN));
    }

    /// One reading of the cable in 400 ms is enough.
    #[test]
    fn a_reading_that_flickers_is_a_cable() {
        let mut pilot = ProximityPilot::new();
        for now in (0..10_000).step_by(10) {
            let millivolts = if now % 400 == 0 { 500 } else { OPEN };
            assert!(update(&mut pilot, now, millivolts), "{now} ms");
        }
    }
}
