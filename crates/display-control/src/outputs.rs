//! What the display shows.

use crate::needle::NeedleSpeed;
use aphid_can::{Direction, StateOfCharge};
use ecu_core::{Distance, Power};

/// Everything the application decides in one step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outputs {
    pub view: View,
    /// The display may go to sleep.
    pub sleep: bool,
}

/// The values on the screen. A value that is not known is not in the view,
/// so an old one cannot be drawn by mistake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// Nothing keeps the display awake, so the backlight is off.
    #[default]
    Off,
    /// Nothing recent from the VCM, so only what cannot be wrong without it is
    /// shown.
    Blank {
        /// The last reading. `None` when none has arrived since the display
        /// woke, or the VCM does not know it.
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
    /// As in [`View::Blank`].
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
