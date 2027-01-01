//! The tasks that measure between the steps. They leave what they read for the
//! next step, and decide nothing.
//!
//! Neither is guarded by the watchdog. Without its current the application sets
//! an open request, and without a reading of the contacts it reports a
//! mismatch.

use bms_control::amplifiers::AmplifierReading;
use bms_control::auxiliary::MainContacts;
use bms_control::inputs::MAX_CURRENTS;
use ecu_common::Mailbox;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Ticker};

use crate::board::{ContactPins, ShuntPins};

/// The period of the samples, which the charge counter relies on.
const CURRENT_PERIOD: Duration = Duration::from_millis(1);

/// What the shunt gave since the last step.
pub static CURRENTS: Mailbox<Currents> = Mailbox::new();
/// Asks for a reading of the auxiliary contacts.
pub static READ_CONTACTS: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The reading, until the next step takes it.
pub static CONTACTS: Signal<CriticalSectionRawMutex, MainContacts> = Signal::new();

/// The samples of the current, oldest first.
#[derive(Default)]
pub struct Currents {
    samples: [Option<AmplifierReading>; MAX_CURRENTS],
    count: usize,
}

impl Currents {
    /// Drops the sample when no step has taken the others for 20 ms.
    fn push(&mut self, sample: AmplifierReading) {
        if let Some(slot) = self.samples.get_mut(self.count) {
            *slot = Some(sample);
            self.count += 1;
        }
    }

    pub fn into_samples(self) -> [Option<AmplifierReading>; MAX_CURRENTS] {
        self.samples
    }
}

/// Samples the current every millisecond. A sample that a step has held up is
/// taken late, and none is skipped, so each still stands for one millisecond.
#[embassy_executor::task]
pub async fn sample_current(mut shunt: ShuntPins) -> ! {
    let mut ticker = Ticker::every(CURRENT_PERIOD);
    loop {
        ticker.next().await;
        let sample = shunt.read();
        CURRENTS.put(|currents| currents.push(sample));
    }
}

/// Reads the auxiliary contacts when the last step asked for them.
#[embassy_executor::task]
pub async fn read_contacts(mut pins: ContactPins) -> ! {
    loop {
        READ_CONTACTS.wait().await;
        if let Some(contacts) = pins.read().await {
            CONTACTS.signal(contacts);
        }
    }
}
