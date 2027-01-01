//! The parameters of one ECU, and the values they have.

use crate::{CRC, Parameter, ParameterId, Persistence, Range, Value};

/// The parameters of one kind of ECU, in ascending order of their IDs.
///
/// Declare it as a `static`, so that a mistake in it does not compile. A
/// repeated ID:
///
/// ```compile_fail,E0080
/// # use parameters::{Access, Parameter, ParameterId, Persistence, Range, Table};
/// const FAN: Parameter = Parameter {
///     id: ParameterId::new(1),
///     name: "Fan",
///     unit: "",
///     range: Range::Bool { default: true },
///     access: Access::Always,
///     persistence: Persistence::Saved,
/// };
/// static TABLE: Table<2> = Table::new([FAN, FAN]);
/// ```
///
/// A default outside the bounds:
///
/// ```compile_fail,E0080
/// # use parameters::{Access, Parameter, ParameterId, Persistence, Range, Table};
/// static TABLE: Table<1> = Table::new([Parameter {
///     id: ParameterId::new(1),
///     name: "Limit",
///     unit: "mV",
///     range: Range::I32 { default: 21, min: -10, max: 20 },
///     access: Access::Always,
///     persistence: Persistence::Saved,
/// }]);
/// ```
#[derive(Debug)]
pub struct Table<const N: usize> {
    parameters: [Parameter; N],
    rule: fn(&Values<N>) -> bool,
}

impl<const N: usize> Table<N> {
    /// # Panics
    ///
    /// When the IDs do not ascend, or a default is outside its bounds. In a
    /// `static` or a `const` that is a compile error.
    pub const fn new(parameters: [Parameter; N]) -> Self {
        let mut rest = parameters.as_slice();
        while let [parameter, tail @ ..] = rest {
            assert!(
                parameter.range.contains(parameter.range.default()),
                "a default is outside its bounds"
            );
            if let [next, ..] = tail {
                assert!(
                    parameter.id.get() < next.id.get(),
                    "an ID is repeated or out of order"
                );
            }
            rest = tail;
        }

        Self {
            parameters,
            rule: |_| true,
        }
    }

    /// This table with a rule between its parameters, such as a start that has
    /// to be below an end. `rule` says whether values fit together. Each of
    /// them is within its bounds.
    ///
    /// The defaults have to follow the rule. Test that, because it is not
    /// checked here. The rule is not part of the fingerprint.
    pub const fn with_rule(mut self, rule: fn(&Values<N>) -> bool) -> Self {
        self.rule = rule;
        self
    }

    pub const fn parameters(&self) -> &[Parameter; N] {
        &self.parameters
    }

    pub fn get(&self, id: ParameterId) -> Option<&Parameter> {
        self.parameters.iter().find(|parameter| parameter.id == id)
    }

    /// Tells two versions of a table apart: a CRC-32 over everything but the
    /// names. For each parameter, with numbers big-endian:
    ///
    /// | Bytes | Content |
    /// | --- | --- |
    /// | 2 | ID |
    /// | 1 | Type: 0 `bool`, 1 `u32`, 2 `i32` |
    /// | 1 + n | Length of the unit in bytes, and the unit in UTF-8 |
    /// | 4, 4, 4 | Default, minimum and maximum. 0 and 1 bound a `bool` |
    /// | 1 | [`Access`](crate::Access) |
    /// | 1 | [`Persistence`] |
    pub fn fingerprint(&self) -> u32 {
        let mut digest = CRC.digest();
        for parameter in &self.parameters {
            let range = &parameter.range;
            let kind = match range {
                Range::Bool { .. } => 0,
                Range::U32 { .. } => 1,
                Range::I32 { .. } => 2,
            };
            digest.update(&parameter.id.get().to_be_bytes());
            digest.update(&[kind, parameter.unit.len() as u8]);
            digest.update(parameter.unit.as_bytes());
            for value in [range.default(), range.min(), range.max()] {
                digest.update(&value.to_bits().to_be_bytes());
            }
            digest.update(&[parameter.access as u8, parameter.persistence as u8]);
        }
        digest.finalize()
    }
}

/// The value in use of every parameter in a [`Table`].
#[derive(Debug, Clone)]
pub struct Values<const N: usize> {
    table: &'static Table<N>,
    /// In the order of the table.
    values: [Value; N],
}

impl<const N: usize> Values<N> {
    /// Every parameter at its default.
    pub fn defaults(table: &'static Table<N>) -> Self {
        Self {
            table,
            values: table.parameters.map(|parameter| parameter.range.default()),
        }
    }

    pub const fn table(&self) -> &'static Table<N> {
        self.table
    }

    /// The value in use. `None` when the table does not have the parameter.
    pub fn get(&self, id: ParameterId) -> Option<Value> {
        self.iter()
            .find(|(parameter, _)| parameter.id == id)
            .map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static Parameter, Value)> {
        self.table.parameters.iter().zip(self.values)
    }

    /// Whether the values follow the rule of the table.
    pub(crate) fn fit_together(&self) -> bool {
        (self.table.rule)(self)
    }

    /// The parameters that a save stores.
    pub(crate) fn saved(&self) -> impl Iterator<Item = (ParameterId, Value)> {
        self.iter()
            .filter(|(parameter, _)| parameter.persistence == Persistence::Saved)
            .map(|(parameter, value)| (parameter.id, value))
    }

    /// Sets a value that does not come from the bus, such as in a table that
    /// only describes a record in the memory. `false`, and nothing changes,
    /// when the table does not have the parameter or the value is outside
    /// its bounds.
    pub fn set_checked(&mut self, id: ParameterId, value: Value) -> bool {
        let valid = self
            .table
            .get(id)
            .is_some_and(|parameter| parameter.range.contains(value));
        if valid {
            self.set(id, value);
        }
        valid
    }

    /// Whether the value changed. The caller has checked it.
    pub(crate) fn set(&mut self, id: ParameterId, value: Value) -> bool {
        self.iter_mut()
            .find(|(parameter, _)| parameter.id == id)
            .is_some_and(|(_, current)| core::mem::replace(current, value) != value)
    }

    /// Sets every saved parameter to its default. Whether any value changed.
    pub(crate) fn restore_defaults(&mut self) -> bool {
        let mut changed = false;
        for (parameter, value) in self.iter_mut() {
            if parameter.persistence == Persistence::Saved {
                let default = parameter.range.default();
                changed |= core::mem::replace(value, default) != default;
            }
        }
        changed
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = (&'static Parameter, &mut Value)> {
        self.table.parameters.iter().zip(&mut self.values)
    }
}
