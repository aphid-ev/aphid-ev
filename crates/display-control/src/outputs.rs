//! What the display shows.

use crate::needle::NeedleSpeed;
use crate::odometer::Distance;
use can2::{Direction, StateOfCharge};
use ecu_core::Power;

/// Everything the application decides in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outputs {
    pub view: View,
    /// The reading to store. `None` while it is not known.
    pub odometer: Option<Distance>,
    /// The display may go to sleep. The binary stores the odometer first.
    pub sleep: bool,
}

/// The values on the screen. A value that is not known is not in the view,
/// so an old one cannot be drawn by mistake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// Nothing keeps the display awake, so the backlight is off.
    #[default]
    Off,
    /// Nothing recent from the VCM, so only what the display knows by itself
    /// is shown.
    Blank {
        odometer: Option<Distance>,
        /// The green turn signal lamp. It does not come from the VCM.
        turn_signal: bool,
    },
    /// The car is awake and not charging, also when it stands still.
    Driving(Driving),
    Charging(Charging),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Driving {
    pub speed: NeedleSpeed,
    /// `None` until both BMS controllers have reported to the VCM.
    pub state_of_charge: Option<StateOfCharge>,
    pub direction: Direction,
    /// The green READY.
    pub ready: bool,
    /// `None` when the stored reading could not be read.
    pub odometer: Option<Distance>,
    /// The green turn signal lamp.
    pub turn_signal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charging {
    /// `None` until both BMS controllers have reported to the VCM.
    pub state_of_charge: Option<StateOfCharge>,
    /// Negative into the battery, as in the message. `None` without a
    /// recent message.
    pub power: Option<Power>,
    /// The green turn signal lamp.
    pub turn_signal: bool,
}
