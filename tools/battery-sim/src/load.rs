//! The current that the car takes from the battery, or puts into it.

/// The charge current of the OBC in A.
pub const CHARGE_CURRENT: f64 = 12.0;
/// The voltage of the highest cell at which a charge ends.
pub const CHARGE_END: f64 = 4.10;
/// The voltage of the lowest cell at which a drive ends.
pub const DRIVE_END: f64 = 3.00;

/// How fast the inverter and the charger follow a change, as the time
/// constant in seconds.
pub const RESPONSE: f64 = 0.05;

/// Two minutes of driving, repeated: seconds, and the current in A with
/// straight lines between. The mean is 32 A, which empties the battery in
/// about four hours.
const DRIVE: [(f64, f64); 13] = [
    (0.0, 0.0),
    (2.0, 150.0),
    (10.0, 180.0),
    (13.0, 35.0),
    (45.0, 30.0),
    (47.0, -60.0),
    (53.0, -40.0),
    (55.0, 0.0),
    (70.0, 0.0),
    (73.0, 110.0),
    (80.0, 35.0),
    (105.0, 35.0),
    (112.0, -50.0),
];
const DRIVE_PERIOD: f64 = 120.0;

/// What the car does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Accelerations, a steady speed and regeneration.
    Drive,
    /// A constant current from the OBC.
    Charge,
    /// This current in A, positive out of the battery. More than the limits
    /// allow gives what they allow.
    Constant(i32),
    /// Parked with the contactors closed, without any current.
    Rest,
}

impl Profile {
    /// The current that the car asks for, `seconds` into the profile.
    pub fn current(self, seconds: f64) -> f64 {
        match self {
            Self::Drive => Self::drive(seconds % DRIVE_PERIOD),
            Self::Charge => -CHARGE_CURRENT,
            Self::Constant(current) => f64::from(current),
            Self::Rest => 0.0,
        }
    }

    fn drive(seconds: f64) -> f64 {
        let after = DRIVE.partition_point(|(time, _)| *time <= seconds);
        let (from, start) = DRIVE[after - 1];
        let (to, end) = DRIVE.get(after).copied().unwrap_or((DRIVE_PERIOD, 0.0));
        start + (end - start) * (seconds - from) / (to - from)
    }

    /// Whether the profile ends with these voltages of the lowest and the
    /// highest cell.
    fn ends(self, (low, high): (f64, f64)) -> bool {
        match self {
            Self::Drive => low <= DRIVE_END,
            Self::Charge => high >= CHARGE_END,
            Self::Constant(_) | Self::Rest => false,
        }
    }
}

/// The most current that the car may take and put in, both positive, in A.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Limits {
    pub discharge: f64,
    pub charge: f64,
}

/// The car as a load. After the end of the profile it asks for no current
/// until it gets another one.
#[derive(Debug, Clone)]
pub struct Load {
    profile: Profile,
    ended: bool,
    current: f64,
}

impl Load {
    pub const fn new(profile: Profile) -> Self {
        Self {
            profile,
            ended: false,
            current: 0.0,
        }
    }

    /// Changes the profile. The current goes on from where it is.
    pub fn set_profile(&mut self, profile: Profile) {
        self.profile = profile;
        self.ended = false;
    }

    /// Whether the charge cable is connected, also after the end of the charge.
    pub fn is_charging(&self) -> bool {
        self.profile == Profile::Charge
    }

    /// The current after `step` seconds, at `seconds` into the profile. It
    /// follows what the car asks for within `limits`.
    pub fn follow(&mut self, seconds: f64, limits: Limits, step: f64) -> f64 {
        let wanted = if self.ended {
            0.0
        } else {
            self.profile.current(seconds)
        };
        let allowed = wanted.clamp(-limits.charge, limits.discharge);
        self.current += (allowed - self.current) * step / RESPONSE;
        // Otherwise it never gets there.
        if (allowed - self.current).abs() < 1.0e-9 {
            self.current = allowed;
        }
        self.current
    }

    /// The contactors are open, so no current flows.
    pub fn disconnect(&mut self) {
        self.current = 0.0;
    }

    /// Takes the voltages of the lowest and the highest cell in the battery.
    pub fn update(&mut self, cells: (f64, f64)) {
        self.ended |= self.profile.ends(cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Limits = Limits {
        discharge: 250.0,
        charge: 100.0,
    };

    /// The current after a second at the start of the profile.
    fn settled(load: &mut Load, limits: Limits) -> f64 {
        for _ in 0..999 {
            load.follow(0.0, limits, 0.001);
        }
        load.follow(0.0, limits, 0.001)
    }

    #[test]
    fn a_drive_accelerates_and_regenerates() {
        let currents: Vec<f64> = (0..12_000)
            .map(|step| Profile::Drive.current(f64::from(step) / 100.0))
            .collect();
        let mean = currents.iter().sum::<f64>() / currents.len() as f64;

        assert_eq!(currents.iter().copied().fold(0.0, f64::max), 180.0);
        assert_eq!(currents.iter().copied().fold(0.0, f64::min), -60.0);
        assert!((30.0..34.0).contains(&mean), "{mean}");
        // No jump, also not where it repeats.
        assert!(
            currents
                .iter()
                .zip(currents.iter().cycle().skip(1))
                .all(|(a, b)| (a - b).abs() < 1.0)
        );
        assert_eq!(Profile::Drive.current(2.0), Profile::Drive.current(122.0));
    }

    #[test]
    fn a_charge_ends_at_its_voltage_and_does_not_start_again() {
        let mut load = Load::new(Profile::Charge);
        for (highest, expected) in [(4.099, -12.0), (4.10, 0.0), (4.09, 0.0)] {
            load.update((4.00, highest));
            let current = settled(&mut load, WIDE);
            assert!((current - expected).abs() < 1e-6, "{highest} V: {current}");
        }
    }

    #[test]
    fn the_current_stays_within_the_limits_of_its_direction() {
        let narrow = Limits {
            discharge: 30.0,
            charge: 5.0,
        };
        for (wanted, expected) in [(200, 30.0), (20, 20.0), (-50, -5.0), (-3, -3.0)] {
            let current = settled(&mut Load::new(Profile::Constant(wanted)), narrow);
            assert!((current - expected).abs() < 1e-6, "{wanted} A: {current}");
        }
    }

    #[test]
    fn the_current_follows_with_a_time_constant_of_50_ms() {
        let mut load = Load::new(Profile::Constant(100));
        let current = (0..50).fold(0.0, |_, _| load.follow(0.0, WIDE, 0.001));
        assert!((62.0..65.0).contains(&current), "{current}");

        load.disconnect();
        assert_eq!(load.follow(0.0, Limits::default(), 0.001), 0.0);
    }
}
