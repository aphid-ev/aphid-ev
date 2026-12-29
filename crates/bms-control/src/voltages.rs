//! Whether the two pack voltages can be trusted.
//!
//! Safety-relevant: the checks for a welded contactor and for the precharge
//! use these voltages. The `contactors` wiki page has the rules under
//! "Voltage measurements".

use crate::inputs::PackVoltages;
use ecu_core::{Debounce, Duration, Fraction, Instant, Millivolts};

/// How far the stack voltage may be from the sum of the cells, as a part of
/// the sum.
pub const STACK_TOLERANCE: Fraction = Fraction::from_percent(2);
/// How long they differ before that is a fault. The cells are read every
/// 100 ms, so the sum lags behind when the current changes.
pub const STACK_FAULT_DELAY: Duration = Duration::from_secs(1);

/// How long the pack has been connected before the output voltage is
/// checked.
pub const LEAD_SETTLE: Duration = Duration::from_millis(100);
/// The output voltage of a broken lead is below this part of the stack
/// voltage.
pub const LEAD_LIMIT: Fraction = Fraction::from_percent(50);
/// How long it is below the limit before the lead counts as broken.
pub const LEAD_FAULT_DELAY: Duration = Duration::from_millis(50);

/// Compares the stack voltage with the sum of the cells.
#[derive(Debug, Clone)]
pub struct StackCheck {
    fault: Debounce,
}

impl StackCheck {
    /// It reports a fault until the two have agreed once.
    pub const fn new() -> Self {
        Self {
            fault: Debounce::new(true, STACK_FAULT_DELAY, Duration::ZERO),
        }
    }

    /// Whether there is a fault at `now`. Two voltages of which one is not
    /// known do not agree.
    pub fn update(
        &mut self,
        now: Instant,
        stack: Option<Millivolts>,
        cells: Option<Millivolts>,
    ) -> bool {
        let agree = matches!(
            (stack, cells),
            (Some(stack), Some(cells)) if stack.abs_diff(cells) <= cells * STACK_TOLERANCE
        );
        self.fault.update(now, !agree)
    }
}

impl Default for StackCheck {
    fn default() -> Self {
        Self::new()
    }
}

/// What the BMS knows about the lead that measures the output voltage. It
/// keeps this in the FRAM, because it can only check the lead while the pack
/// is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LeadState {
    Intact,
    Broken,
}

/// Finds a broken lead of the output voltage, and hides the voltage that it
/// gives. A broken lead reads 0 V, which would pass the check for a welded
/// contactor.
#[derive(Debug, Clone)]
pub struct OutputLead {
    /// `None` without a valid copy in the FRAM.
    state: Option<LeadState>,
    settled: Debounce,
    low: Debounce,
}

impl OutputLead {
    /// The lead as the BMS starts, with what was `stored`.
    pub const fn new(stored: Option<LeadState>) -> Self {
        Self {
            state: stored,
            settled: Debounce::new(false, LEAD_SETTLE, Duration::ZERO),
            low: Debounce::new(false, LEAD_FAULT_DELAY, Duration::ZERO),
        }
    }

    /// What to keep in the FRAM.
    pub const fn state(&self) -> Option<LeadState> {
        self.state
    }

    /// The lead has been repaired. Only the service tool may say so. A key
    /// cycle, a reset and the fault clear of the VCM do not.
    pub const fn clear(&mut self) {
        self.state = Some(LeadState::Intact);
    }

    /// Checks the lead with the voltages measured at `now`, and returns them
    /// without an output voltage that cannot be trusted. `connected` says
    /// that both main contactors are on.
    pub fn update(
        &mut self,
        now: Instant,
        connected: bool,
        voltages: PackVoltages,
    ) -> PackVoltages {
        let settled = self.settled.update(now, connected);
        let low = matches!(
            (voltages.stack, voltages.output),
            (Some(stack), Some(output)) if output < stack * LEAD_LIMIT
        );
        if self.low.update(now, settled && low) {
            self.state = Some(LeadState::Broken);
        }

        PackVoltages {
            output: voltages
                .output
                .filter(|_| self.state == Some(LeadState::Intact)),
            ..voltages
        }
    }
}

#[cfg(test)]
mod tests;
