//! The BMS application's state and its step function.

use crate::auxiliary::{ContactCheck, ContactReport};
use crate::charge::{ChargeCounter, ChargeReceiver, ChargeUpdate};
use crate::config::Config;
use crate::contactors::{Conditions, ContactorControl};
use crate::current::CurrentCorrection;
use crate::inputs::Inputs;
use crate::measurements::Measurements;
use crate::outputs::Outputs;
use crate::voltages::{LeadState, OutputLead, StackCheck};
use can2::{Bms, BmsMeasurements, BmsStatus, STRING_CHARGE_PERIOD_MS, StringCharge};
use ecu_core::filter::Timeout;
use ecu_core::{Application, Duration, Fraction, Instant, Milliamperes};

/// Measures the string current and the charge out of the battery with the
/// shunt, which only the front BMS has.
#[derive(Debug, Clone)]
struct CurrentMeter {
    correction: CurrentCorrection,
    counter: ChargeCounter,
    send: Timeout,
}

/// What the shunt gave in one step.
struct MeterReading {
    /// The mean current since the last step, or `None` without a valid
    /// measurement.
    current: Option<Milliamperes>,
    /// The charge counter, when it is time to send it.
    charge: Option<StringCharge>,
}

impl CurrentMeter {
    const fn new(now: Instant) -> Self {
        Self {
            correction: CurrentCorrection::new(),
            counter: ChargeCounter::new(),
            send: Timeout::started(now, Duration::from_millis(STRING_CHARGE_PERIOD_MS)),
        }
    }

    /// Takes the currents since the last step. `open` says that every output
    /// has been open since then. The two packs are in series, so no current
    /// flows when those of this one are open. Every current is corrected
    /// here, before anything uses it.
    fn step(&mut self, now: Instant, inputs: &Inputs, open: bool, gain: Fraction) -> MeterReading {
        let currents = inputs.currents.into_iter().flatten();

        self.correction.measure_offset(now, open, currents.clone());
        let mut sum = 0;
        let mut count = 0;
        for raw in currents {
            let current = self.correction.correct(raw, gain);
            if !open {
                self.counter.add_millisecond(current);
            }
            sum += i64::from(current.get());
            count += 1;
        }

        MeterReading {
            current: sum
                .checked_div(count)
                .and_then(|mean| i32::try_from(mean).ok())
                .map(Milliamperes::new),
            charge: self.send.is_expired(now).then(|| {
                self.send.restart(now);
                self.counter.reading()
            }),
        }
    }
}

/// The application of one BMS controller. A new one is made at every wake.
#[derive(Debug, Clone)]
pub struct BmsController {
    contactors: ContactorControl,
    contacts: ContactCheck,
    output_lead: OutputLead,
    stack: StackCheck,
    /// `None` in the rear BMS.
    meter: Option<CurrentMeter>,
    measurements: Measurements,
    receiver: ChargeReceiver,
    charge: Option<ChargeUpdate>,
}

impl BmsController {
    /// The application of `bms` as it wakes at `now`. `output_lead` comes
    /// from the FRAM, and is `None` without a valid copy there.
    pub const fn new(now: Instant, bms: Bms, output_lead: Option<LeadState>) -> Self {
        Self {
            contactors: ContactorControl::new(now, bms),
            contacts: ContactCheck::new(now),
            output_lead: OutputLead::new(output_lead),
            stack: StackCheck::new(),
            meter: match bms {
                Bms::Front => Some(CurrentMeter::new(now)),
                Bms::Rear => None,
            },
            measurements: Measurements::new(),
            receiver: ChargeReceiver::new(),
            charge: None,
        }
    }

    /// The measurements with their ages.
    pub const fn measurements(&self) -> &Measurements {
        &self.measurements
    }

    /// What the last step learned about the charge out of the battery.
    /// `None` when it had no new reading.
    pub const fn charge(&self) -> Option<ChargeUpdate> {
        self.charge
    }
}

impl Application for BmsController {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = Config;

    /// Runs one step at `now`, every 10 ms. The `config` has passed
    /// [`Config::check`].
    fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs {
        // As the last step left them, which is how they were while the
        // inputs were measured.
        let before = self.contactors.outputs();
        // Without safe power the contactors release, but then this step also
        // opens the outputs, long before a lead counts as broken.
        let voltages = self
            .output_lead
            .update(now, before.is_closed(), inputs.voltages);
        self.measurements.update_boards(now, &inputs.boards);

        // The front BMS takes its own reading when it sends it, so both
        // controllers estimate from the same numbers.
        let (reading, string_charge, current) = match &mut self.meter {
            Some(meter) => {
                let reading = meter.step(now, inputs, before.is_open(), config.current_gain);
                self.measurements.update_current(now, reading.current);
                (reading.charge, reading.charge, reading.current)
            }
            None => {
                if let Some(current) = inputs.received.string_current {
                    self.measurements.receive_current(now, current);
                }
                (inputs.received.string_charge, None, None)
            }
        };
        self.charge = reading.and_then(|reading| self.receiver.receive(now, reading));

        let conditions = Conditions {
            safe_power: inputs.safe_power,
            measurements: self.measurements.freshness(now),
            voltages,
            // Nothing checks the limits of the cells and the current yet.
            trip: None,
        };
        let contactors = self
            .contactors
            .step(now, inputs.received.contactor_command, conditions);

        let contacts = if config.auxiliary_contacts {
            self.contacts.step(now, contactors.into(), inputs.contacts)
        } else {
            // It starts over if the parameter turns the check on again.
            self.contacts = ContactCheck::new(now);
            ContactReport {
                mismatch: false,
                read: false,
            }
        };
        let cells = self.measurements.cell_sum(now);

        Outputs {
            contactors,
            status: BmsStatus {
                state: self.contactors.state(),
                contactors,
                safe_power: inputs.safe_power,
                stack_voltage_fault: self.stack.update(now, voltages.stack, cells),
                contact_mismatch: contacts.mismatch,
                // The limits are zero until something calculates them.
                ..BmsStatus::default()
            },
            measurements: BmsMeasurements {
                stack: voltages.stack.map(Into::into),
                output: voltages.output.map(Into::into),
                current: current.map(Into::into),
            },
            read_contacts: contacts.read,
            output_lead: self.output_lead.state(),
            string_charge,
        }
    }
}

#[cfg(test)]
mod tests;
