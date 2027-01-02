//! What the BMS application sets each step. The binary applies all of it
//! every time.

use crate::inputs::PerCell;
use crate::state_of_charge::ChargeEstimate;
use crate::voltages::LeadState;
use aphid_can::{
    BmsMeasurements, BmsStatus, CellExtremes, CellTemperatures, CellVoltages, Contactors,
};
use ecu_core::SleepStatus;

/// Every output of a BMS controller. `Default` has every contactor open and
/// a status that is blocked.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outputs {
    /// The low sides of the contactor coils, true for on.
    pub contactors: Contactors,
    /// Whether to send the messages below. When the BMS may sleep, the binary
    /// puts the CAN transceiver to sleep, which switches the supply off. Never
    /// with an output to a contactor on.
    pub sleep: SleepStatus,
    /// To send on Aphid-CAN in every step.
    pub status: BmsStatus,
    /// To send on Aphid-CAN in every step.
    pub measurements: BmsMeasurements,
    /// To send on Aphid-CAN in this step, if there is one.
    pub cell_extremes: Option<CellExtremes>,
    /// To send on Aphid-CAN in this step, if there is one.
    pub cell_voltages: Option<CellVoltages>,
    /// To send on Aphid-CAN in this step, if there is one.
    pub cell_temperatures: Option<CellTemperatures>,
    /// The cells to discharge through their balancing resistors. This does not
    /// keep the BMS awake. The VCM does, for as long as it wants balancing.
    pub balancing: PerCell<bool>,
    /// Read the auxiliary contacts now, for the next step. A reading takes a
    /// pulse of 5 ms, which the binary makes.
    pub read_contacts: bool,
    /// To keep in the FRAM. The binary writes it when it differs from what is
    /// there. `None` when the FRAM had no valid copy, and nothing is written.
    pub output_lead: Option<LeadState>,
    /// The state of charge, to keep in the FRAM in the same way. `None` until
    /// every cell has been read once. It changes once a second.
    pub charge: Option<ChargeEstimate>,
    /// The BMS resets into its bootloader, after the binary has applied
    /// everything else. Never with an output to a contactor on.
    pub reset: bool,
}
