//! The BMS application's state and its step function.

use crate::charge::{ChargeCounter, ChargeReceiver, ChargeUpdate};
use crate::current::CurrentOffset;
use crate::inputs::Inputs;
use crate::outputs::Outputs;
use can2::{Bms, Contactors, STRING_CHARGE_PERIOD_MS, StringCharge};
use ecu_core::filter::Timeout;
use ecu_core::{Application, Duration, Instant};

/// Measures the charge out of the battery with the shunt, which only the
/// front BMS has.
#[derive(Debug, Clone)]
struct ChargeMeter {
    offset: CurrentOffset,
    counter: ChargeCounter,
    send: Timeout,
}

impl ChargeMeter {
    const fn new(now: Instant) -> Self {
        Self {
            offset: CurrentOffset::new(),
            counter: ChargeCounter::new(),
            send: Timeout::started(now, Duration::from_millis(STRING_CHARGE_PERIOD_MS)),
        }
    }

    /// Takes the currents since the last step. Returns the reading when it
    /// is time to send it.
    fn step(&mut self, now: Instant, inputs: &Inputs) -> Option<StringCharge> {
        // The two packs are in series, so no current flows when the outputs
        // of this one are open.
        let open = inputs.contactors == Contactors::default();
        let currents = inputs.currents.into_iter().flatten();

        self.offset.update(now, open, currents.clone());
        if !open {
            for current in currents {
                self.counter.add_millisecond(current - self.offset.get());
            }
        }

        self.send.is_expired(now).then(|| {
            self.send.restart(now);
            self.counter.reading()
        })
    }
}

/// The application of one BMS controller. A new one is made at every wake.
#[derive(Debug, Clone)]
pub struct BmsController {
    /// `None` in the rear BMS.
    meter: Option<ChargeMeter>,
    receiver: ChargeReceiver,
    charge: Option<ChargeUpdate>,
}

impl BmsController {
    /// The application of `bms` as it wakes at `now`.
    pub const fn new(now: Instant, bms: Bms) -> Self {
        Self {
            meter: match bms {
                Bms::Front => Some(ChargeMeter::new(now)),
                Bms::Rear => None,
            },
            receiver: ChargeReceiver::new(),
            charge: None,
        }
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
    type Config = ();

    /// Runs one step at `now`, every 10 ms.
    fn step(&mut self, now: Instant, inputs: &Inputs, _config: &()) -> Outputs {
        // The front BMS takes its own reading when it sends it, so both
        // controllers estimate from the same numbers.
        let (reading, string_charge) = match &mut self.meter {
            Some(meter) => {
                let reading = meter.step(now, inputs);
                (reading, reading)
            }
            None => (inputs.received.string_charge, None),
        };
        self.charge = reading.and_then(|reading| self.receiver.receive(now, reading));

        Outputs { string_charge }
    }
}

#[cfg(test)]
mod tests;
