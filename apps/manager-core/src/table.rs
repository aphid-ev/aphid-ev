//! The parameter tables of the ECUs, which this program is built with.

use boot_protocol::EcuType;
use parameters::{Info, Parameter, ParameterId, Table};

/// The [`Table`] of an ECU, without its length in the type.
#[derive(Debug, Clone, Copy)]
pub struct EcuTable {
    parameters: &'static [Parameter],
    fingerprint: u32,
}

impl EcuTable {
    /// The one place that says which ECU has which table. `None` for an ECU
    /// without parameters.
    pub fn of(ecu: EcuType) -> Option<Self> {
        match ecu {
            EcuType::VcmMain => Some(Self::from(&vcm_control::settings::TABLE)),
            EcuType::VcmSupervisor | EcuType::Bms | EcuType::Display => None,
        }
    }

    /// In ascending order of their IDs.
    pub fn parameters(&self) -> &'static [Parameter] {
        self.parameters
    }

    pub fn get(&self, id: ParameterId) -> Option<&'static Parameter> {
        self.parameters.iter().find(|parameter| parameter.id == id)
    }

    /// Whether the firmware that answered with `info` was built from the same
    /// table. With another one, either side can have a parameter that the other
    /// does not know, or other limits.
    pub fn is_that_of(&self, info: &Info) -> bool {
        self.fingerprint == info.fingerprint
    }
}

impl<const N: usize> From<&'static Table<N>> for EcuTable {
    fn from(table: &'static Table<N>) -> Self {
        Self {
            parameters: table.parameters(),
            fingerprint: table.fingerprint(),
        }
    }
}
