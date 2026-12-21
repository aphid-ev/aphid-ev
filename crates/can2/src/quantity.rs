//! The quantities the messages carry, each in the resolution of its field.

/// A speed in 0.1 km/h, without a direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Speed(u16);

impl Speed {
    pub const ZERO: Self = Self(0);

    pub const fn from_deci_kmh(deci_kmh: u16) -> Self {
        Self(deci_kmh)
    }

    pub const fn as_deci_kmh(self) -> u16 {
        self.0
    }
}

/// How full the battery is, in 0.5 % and at most 100 %.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct StateOfCharge(u8);

impl StateOfCharge {
    pub const EMPTY: Self = Self(0);
    pub const FULL: Self = Self(200);

    /// `None` above 100 %.
    pub const fn from_half_percent(half_percent: u8) -> Option<Self> {
        if half_percent <= Self::FULL.0 {
            Some(Self(half_percent))
        } else {
            None
        }
    }

    pub const fn as_half_percent(self) -> u8 {
        self.0
    }
}

/// A battery power in 10 W, which reaches 327 kW. Positive out of the
/// battery, negative into it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Power(i16);

impl Power {
    pub const ZERO: Self = Self(0);

    pub const fn from_decawatts(decawatts: i16) -> Self {
        Self(decawatts)
    }

    pub const fn as_decawatts(self) -> i16 {
        self.0
    }
}
