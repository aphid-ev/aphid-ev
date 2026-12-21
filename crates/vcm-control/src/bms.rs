//! Stand-ins for the CAN2 messages between the VCM and the BMS
//! controllers, until the CAN2 message crate (6duk.n3) defines them. They
//! carry only what the application uses so far, and no layout.

/// What a BMS's fast status carries. The application uses only its arrival
/// so far. The CAN2 crate checks the alive counter and the CRC before a
/// frame becomes one of these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BmsFastStatus {}

/// The contactor command to one BMS: one bit per output, and the fault
/// clear bit. `Default` has every output open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ContactorCommand {
    pub negative: bool,
    pub positive: bool,
    /// Only the front BMS has a precharge contactor.
    pub precharge: bool,
    pub fault_clear: bool,
}
