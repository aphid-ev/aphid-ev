//! What the VCM keeps in its FRAM, and where. The `parameters` wiki page has the
//! same table under "Other stored values".
//!
//! A place must stay the same in every version of the firmware, or a new
//! version does not find what an old one stored.

use core::ops::Range;

use parameters::{
    Access, Parameter, ParameterId, Persistence, Record, RecordStore, Table, Value, Values,
};

use crate::fault_log::FaultLog;

/// The size of the FM25V02A in bytes.
pub const CAPACITY: u32 = 32_768;
/// Two copies of 512 bytes, which hold up to 83 parameters each.
pub const PARAMETERS: Range<u32> = 0..1_024;
pub const ODOMETER: Range<u32> = 1_024..1_056;
/// The number of the last wake.
pub const WAKE: Range<u32> = 1_056..1_088;
pub const FAULT_LOG: Range<u32> = 2_048..2_048 + FaultLog::LEN;

const _: () = {
    assert!(PARAMETERS.end <= ODOMETER.start);
    assert!(ODOMETER.end <= WAKE.start);
    assert!(WAKE.end <= FAULT_LOG.start);
    assert!(FAULT_LOG.end <= CAPACITY);
};

/// The reading in metres.
pub type OdometerStore = RecordStore<StoredNumber<{ ODOMETER.start }>, 1, 16>;
pub type WakeStore = RecordStore<StoredNumber<{ WAKE.start }>, 1, 16>;

/// A number with its own 32 bytes from `ADDRESS`. A new FRAM stands for zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredNumber<const ADDRESS: u32>(pub u32);

impl<const ADDRESS: u32> StoredNumber<ADDRESS> {
    const ID: ParameterId = ParameterId::new(1);
    /// Stands for a copy without the number.
    const MISSING: u32 = u32::MAX;
}

impl<const ADDRESS: u32> Record<1> for StoredNumber<ADDRESS> {
    const PLACE: Range<u32> = ADDRESS..ADDRESS + 32;
    const TABLE: &'static Table<1> = &Table::new([Parameter {
        id: Self::ID,
        name: "",
        unit: "",
        range: parameters::Range::U32 {
            default: Self::MISSING,
            min: 0,
            max: u32::MAX,
        },
        access: Access::Always,
        persistence: Persistence::Saved,
    }]);
    const BLANK: Option<Self> = Some(Self(0));

    fn encode(self) -> Values<1> {
        let mut values = Values::defaults(Self::TABLE);
        values.set_checked(Self::ID, Value::U32(self.0));
        values
    }

    fn decode(values: &Values<1>) -> Option<Self> {
        match values.get(Self::ID)? {
            Value::U32(Self::MISSING) => None,
            Value::U32(number) => Some(Self(number)),
            _ => None,
        }
    }
}
