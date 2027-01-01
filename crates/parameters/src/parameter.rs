//! One parameter: what identifies it, and which values it may take.

/// Identifies a parameter within one ECU. An ID keeps its meaning for good:
/// a parameter whose type or unit changes gets a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParameterId(u16);

impl ParameterId {
    pub const fn new(id: u16) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// The value of a parameter, in its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    U32(u32),
    I32(i32),
}

impl Value {
    /// The four bytes that stand for this value on the bus and in the
    /// memory, as a number. They do not say which type it has.
    pub const fn to_bits(self) -> u32 {
        match self {
            Self::Bool(value) => value as u32,
            Self::U32(value) => value,
            Self::I32(value) => value.cast_unsigned(),
        }
    }
}

/// The type of a parameter, its default and its bounds. Both bounds are
/// allowed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Bool { default: bool },
    U32 { default: u32, min: u32, max: u32 },
    I32 { default: i32, min: i32, max: i32 },
}

impl Range {
    pub const fn default(&self) -> Value {
        match *self {
            Self::Bool { default } => Value::Bool(default),
            Self::U32 { default, .. } => Value::U32(default),
            Self::I32 { default, .. } => Value::I32(default),
        }
    }

    pub const fn min(&self) -> Value {
        match *self {
            Self::Bool { .. } => Value::Bool(false),
            Self::U32 { min, .. } => Value::U32(min),
            Self::I32 { min, .. } => Value::I32(min),
        }
    }

    pub const fn max(&self) -> Value {
        match *self {
            Self::Bool { .. } => Value::Bool(true),
            Self::U32 { max, .. } => Value::U32(max),
            Self::I32 { max, .. } => Value::I32(max),
        }
    }

    /// Whether `value` has the type of this range and is within the bounds.
    pub const fn contains(&self, value: Value) -> bool {
        match (*self, value) {
            (Self::Bool { .. }, Value::Bool(_)) => true,
            (Self::U32 { min, max, .. }, Value::U32(value)) => min <= value && value <= max,
            (Self::I32 { min, max, .. }, Value::I32(value)) => min <= value && value <= max,
            _ => false,
        }
    }

    /// Reads `bits` in the type of this range, without checking the bounds:
    /// an ECU with other bounds can answer with a value outside these.
    /// `None` for a `bool` that is neither 0 nor 1.
    pub const fn value_from_bits(&self, bits: u32) -> Option<Value> {
        match (self, bits) {
            (Self::Bool { .. }, 0) => Some(Value::Bool(false)),
            (Self::Bool { .. }, 1) => Some(Value::Bool(true)),
            (Self::Bool { .. }, _) => None,
            (Self::U32 { .. }, bits) => Some(Value::U32(bits)),
            (Self::I32 { .. }, bits) => Some(Value::I32(bits.cast_signed())),
        }
    }

    /// Reads `bits` in the type of this range. `None` outside the bounds.
    pub fn checked_from_bits(&self, bits: u32) -> Option<Value> {
        self.value_from_bits(bits)
            .filter(|value| self.contains(*value))
    }
}

/// When a parameter can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Access {
    Always = 0,
    /// Only in the safe state of the ECU, for a parameter that affects
    /// safety.
    SafeState = 1,
    /// Never. The ECU measures the value itself, on a
    /// [`Request::Measure`](crate::Request::Measure) in the safe state.
    Measured = 2,
}

/// Who stores a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Persistence {
    /// The [`Store`](crate::Store), on a save.
    Saved = 0,
    /// The application, which also changes it, such as an odometer. Saving,
    /// loading and restoring the defaults leave it alone.
    Live = 1,
}

/// One row of a [`Table`](crate::Table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameter {
    pub id: ParameterId,
    /// Text for the app.
    pub name: &'static str,
    /// Such as `mV`, or `0.01 %` for a value in hundredths of a percent.
    pub unit: &'static str,
    pub range: Range,
    pub access: Access,
    pub persistence: Persistence,
}
