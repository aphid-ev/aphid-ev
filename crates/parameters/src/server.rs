//! The ECU's side of the protocol.

use embedded_storage::Storage;

use crate::{
    Access, Answer, Info, PROTOCOL_VERSION, ParameterId, Persistence, Refusal, Request, SemVer,
    Store, Value, Values,
};

/// Whether the ECU is in its safe state, such as every contactor open. A
/// parameter that affects safety can only be written then. An ECU that does
/// not know reports [`EcuState::NotSafe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcuState {
    Safe,
    NotSafe,
}

/// What the firmware does with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Action {
    /// Send this answer.
    Answer(Answer),
    /// Call [`Server::save`] and send its answer.
    Save,
    /// Store the new value of this live parameter, and send the answer of
    /// [`Server::finish_live_write`].
    WriteLive(LiveWrite),
    /// Measure this parameter, and send the answer of
    /// [`Server::finish_measurement`].
    Measure(Measurement),
}

/// An accepted write to a live parameter, which the application stores
/// itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveWrite {
    id: ParameterId,
    value: Value,
}

impl LiveWrite {
    pub const fn id(&self) -> ParameterId {
        self.id
    }

    pub const fn value(&self) -> Value {
        self.value
    }
}

/// An accepted request to measure a parameter, which only the application can
/// do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measurement {
    id: ParameterId,
}

impl Measurement {
    pub const fn id(&self) -> ParameterId {
        self.id
    }
}

/// The table has no live parameter with this ID and this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotLive;

/// Holds the values in use, and answers the requests of the service tool.
#[derive(Debug, Clone)]
pub struct Server<const N: usize> {
    values: Values<N>,
    firmware: SemVer,
    unsaved_changes: bool,
}

impl<const N: usize> Server<N> {
    /// Starts with `values`, as [`Store::load`] returned them.
    /// `firmware` is the version in the image header of this firmware.
    pub const fn new(values: Values<N>, firmware: SemVer) -> Self {
        Self {
            values,
            firmware,
            unsaved_changes: false,
        }
    }

    /// The values in use.
    pub const fn values(&self) -> &Values<N> {
        &self.values
    }

    /// Handles a request to this ECU. `state` is the state it is in now.
    pub fn handle(&mut self, request: Request, state: EcuState) -> Action {
        match self.accept(request, state) {
            Ok(action) => action,
            Err(reason) => Action::Answer(Answer::refuse(request, reason)),
        }
    }

    fn accept(&mut self, request: Request, state: EcuState) -> Result<Action, Refusal> {
        let answer = match request {
            Request::Info => Answer::Info(Info {
                protocol_version: PROTOCOL_VERSION,
                unsaved_changes: self.unsaved_changes,
                fingerprint: self.values.table().fingerprint(),
            }),
            Request::Read(id) => {
                let value = self.values.get(id).ok_or(Refusal::UnknownParameter)?;
                Answer::Read {
                    id,
                    bits: value.to_bits(),
                }
            }
            Request::Write { id, bits } => return self.write(id, bits, state),
            Request::Save => return Ok(Action::Save),
            Request::RestoreDefaults => {
                if state != EcuState::Safe {
                    return Err(Refusal::NotInSafeState);
                }
                self.unsaved_changes |= self.values.restore_defaults();
                Answer::DefaultsRestored
            }
            Request::FirmwareVersion => Answer::FirmwareVersion(self.firmware),
            Request::Measure(id) => return self.measure(id, state),
            // An application with a log answers these itself.
            Request::LogInfo
            | Request::ReadLog(_)
            | Request::ClearLog
            | Request::Unknown { .. } => return Err(Refusal::UnknownCommand),
        };

        Ok(Action::Answer(answer))
    }

    fn write(&mut self, id: ParameterId, bits: u32, state: EcuState) -> Result<Action, Refusal> {
        let parameter = self
            .values
            .table()
            .get(id)
            .ok_or(Refusal::UnknownParameter)?;
        if parameter.access == Access::Measured {
            return Err(Refusal::OnlyMeasured);
        }
        let value = parameter
            .range
            .checked_from_bits(bits)
            .ok_or(Refusal::OutOfBounds)?;
        if parameter.access == Access::SafeState && state != EcuState::Safe {
            return Err(Refusal::NotInSafeState);
        }

        Ok(match parameter.persistence {
            Persistence::Live => Action::WriteLive(LiveWrite { id, value }),
            Persistence::Saved => {
                self.change(id, value)?;
                Action::Answer(Answer::Written { id, bits })
            }
        })
    }

    /// Changes a saved parameter to `value`, which is within its bounds, if
    /// that fits together with the others.
    fn change(&mut self, id: ParameterId, value: Value) -> Result<(), Refusal> {
        let mut values = self.values.clone();
        let changed = values.set(id, value);
        if !values.fit_together() {
            return Err(Refusal::Conflict);
        }
        self.values = values;
        self.unsaved_changes |= changed;
        Ok(())
    }

    fn measure(&self, id: ParameterId, state: EcuState) -> Result<Action, Refusal> {
        let parameter = self
            .values
            .table()
            .get(id)
            .ok_or(Refusal::UnknownParameter)?;
        if parameter.access != Access::Measured {
            return Err(Refusal::NotMeasurable);
        }
        if state != EcuState::Safe {
            return Err(Refusal::NotInSafeState);
        }

        Ok(Action::Measure(Measurement { id }))
    }

    /// Ends an [`Action::Measure`]. `measured` is `None` when the application
    /// cannot measure the parameter now.
    pub fn finish_measurement(
        &mut self,
        measurement: Measurement,
        measured: Option<Value>,
    ) -> Answer {
        let Measurement { id } = measurement;
        let result = measured.ok_or(Refusal::NotMeasurable).and_then(|value| {
            let parameter = self.values.table().get(id);
            if parameter.is_some_and(|parameter| parameter.range.contains(value)) {
                self.change(id, value).map(|()| value.to_bits())
            } else {
                Err(Refusal::OutOfBounds)
            }
        });
        match result {
            Ok(bits) => Answer::Measured { id, bits },
            Err(reason) => Answer::refuse(Request::Measure(id), reason),
        }
    }

    /// Stores the values in use, for [`Action::Save`].
    pub fn save<const COPY: usize, M: Storage>(
        &mut self,
        store: &Store<COPY>,
        memory: &mut M,
    ) -> Answer {
        match store.save(memory, &self.values) {
            Ok(()) => {
                self.unsaved_changes = false;
                Answer::Saved
            }
            Err(_) => Answer::refuse(Request::Save, Refusal::NotStored),
        }
    }

    /// Ends an [`Action::WriteLive`]. `stored` says whether the application
    /// has stored the value. If it has not, the old one stays in use.
    pub fn finish_live_write<E>(&mut self, write: LiveWrite, stored: Result<(), E>) -> Answer {
        let LiveWrite { id, value } = write;
        match stored {
            Ok(()) => {
                self.values.set(id, value);
                Answer::Written {
                    id,
                    bits: value.to_bits(),
                }
            }
            Err(_) => Answer::refuse(Request::write(id, value), Refusal::NotStored),
        }
    }

    /// Takes the value that the application has given a live parameter. The
    /// bounds are for writes from outside and do not limit it.
    pub fn update_live(&mut self, id: ParameterId, value: Value) -> Result<(), NotLive> {
        let parameter = self.values.table().get(id).ok_or(NotLive)?;
        let same_type = parameter.range.value_from_bits(value.to_bits()) == Some(value);
        if parameter.persistence != Persistence::Live || !same_type {
            return Err(NotLive);
        }

        self.values.set(id, value);
        Ok(())
    }
}
