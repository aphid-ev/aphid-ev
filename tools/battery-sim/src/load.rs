//! The current that the car takes from the battery, or puts into it.

/// The charge current of the OBC in A.
pub const CHARGE_CURRENT: f64 = 12.0;
/// The voltage of the highest cell at which a charge ends.
pub const CHARGE_END: f64 = 4.10;
/// The voltage of the lowest cell at which a drive ends.
pub const DRIVE_END: f64 = 3.00;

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
    /// Parked with the contactors closed, without any current.
    Rest,
}

impl Profile {
    /// The current that the car asks for, `seconds` into the profile.
    pub fn current(self, seconds: f64) -> f64 {
        match self {
            Self::Drive => Self::drive(seconds % DRIVE_PERIOD),
            Self::Charge => -CHARGE_CURRENT,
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
            Self::Rest => false,
        }
    }
}

/// The car as a load. After the end of the profile it takes no current until
/// it gets another one. It does not follow the current limits of the BMS
/// yet, because nothing calculates them.
#[derive(Debug, Clone)]
pub struct Load {
    profile: Profile,
    ended: bool,
}

impl Load {
    pub const fn new(profile: Profile) -> Self {
        Self {
            profile,
            ended: false,
        }
    }

    /// The current at `seconds`.
    pub fn current(&self, seconds: f64) -> f64 {
        if self.ended {
            0.0
        } else {
            self.profile.current(seconds)
        }
    }

    /// Takes the voltages of the lowest and the highest cell in the battery.
    pub fn update(&mut self, cells: (f64, f64)) {
        self.ended |= self.profile.ends(cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        load.update((4.00, 4.099));
        assert_eq!(load.current(1.0), -12.0);
        load.update((4.00, 4.10));
        assert_eq!(load.current(2.0), 0.0);
        load.update((3.99, 4.09));
        assert_eq!(load.current(3.0), 0.0);
    }
}
