//! What the BMS application sets each step. The binary applies all of it
//! every time.

use can2::StringCharge;

/// Every output of a BMS controller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    /// To send on CAN2 in this step. Always `None` from the rear BMS.
    pub string_charge: Option<StringCharge>,
}
