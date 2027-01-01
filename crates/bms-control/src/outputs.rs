//! What the BMS application sets each step. The binary applies all of it
//! every time.

use crate::inputs::PerCell;
use crate::voltages::LeadState;
use aphid_can::{BmsMeasurements, BmsStatus, CellExtremes, CellValues, Contactors};

/// Every output of a BMS controller. `Default` has every contactor open and
/// a status that is blocked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    /// The low sides of the contactor coils, true for on.
    pub contactors: Contactors,
    /// To send on Aphid-CAN in every step.
    pub status: BmsStatus,
    /// To send on Aphid-CAN in every step.
    pub measurements: BmsMeasurements,
    /// To send on Aphid-CAN in this step, if there is one.
    pub cell_extremes: Option<CellExtremes>,
    /// To send on Aphid-CAN in this step, if there is one.
    pub cell_values: Option<CellValues>,
    /// The cells to discharge through their balancing resistors. This does not
    /// keep the BMS awake. The VCM does, for as long as it wants balancing.
    pub balancing: PerCell<bool>,
    /// Read the auxiliary contacts now, for the next step. A reading takes a
    /// pulse of 5 ms, which the binary makes.
    pub read_contacts: bool,
    /// To keep in the FRAM. The binary writes it when it differs from what is
    /// there. `None` when the FRAM had no valid copy, and nothing is written.
    pub output_lead: Option<LeadState>,
    /// The BMS resets into its bootloader, after the binary has applied
    /// everything else. Never with an output to a contactor on.
    pub reset: bool,
}
