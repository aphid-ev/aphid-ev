//! What the BMS application sets each step. The binary applies all of it
//! every time.

use can2::{BmsStatus, Contactors, StringCharge};

/// Every output of a BMS controller. `Default` has every contactor open and
/// a status that is blocked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    /// The low sides of the contactor coils, true for on.
    pub contactors: Contactors,
    /// To send on CAN2 in every step.
    pub status: BmsStatus,
    /// To send on CAN2 in this step. Always `None` from the rear BMS.
    pub string_charge: Option<StringCharge>,
}
