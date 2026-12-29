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
mod tests {
    use super::*;

    const BROKEN: Option<LeadState> = Some(LeadState::Broken);
    const INTACT: Option<LeadState> = Some(LeadState::Intact);

    const fn mv(millivolts: u32) -> Option<Millivolts> {
        Some(Millivolts::new(millivolts))
    }

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn voltages(stack: Option<Millivolts>, output: Option<Millivolts>) -> PackVoltages {
        PackVoltages { stack, output }
    }

    /// 200 V in the stack, with every reading at one of its limits.
    const LOW: PackVoltages = voltages(mv(200_000), mv(99_999));
    const HALF: PackVoltages = voltages(mv(200_000), mv(100_000));

    #[test]
    fn the_stack_agrees_within_2_percent() {
        for (stack, cells, fault) in [
            (mv(200_000), mv(200_000), false),
            (mv(204_000), mv(200_000), false),
            (mv(204_001), mv(200_000), true),
            (mv(196_000), mv(200_000), false),
            (mv(195_999), mv(200_000), true),
            (mv(0), mv(200_000), true),
            (None, mv(200_000), true),
            (mv(200_000), None, true),
            (None, None, true),
        ] {
            let mut check = StackCheck::new();
            assert_eq!(check.update(ms(0), stack, cells), fault, "{stack:?}");
        }
    }

    /// A step of the current changes the stack voltage before the BMS has read
    /// the cells again.
    #[test]
    fn the_stack_may_differ_for_less_than_a_second() {
        for wrong in [mv(150_000), None] {
            let mut check = StackCheck::new();
            assert!(!check.update(ms(0), mv(200_000), mv(200_000)));
            for now in (10..1_010).step_by(10) {
                assert!(!check.update(ms(now), wrong, mv(200_000)));
            }
            assert!(check.update(ms(1_010), wrong, mv(200_000)));
            assert!(!check.update(ms(1_020), mv(200_000), mv(200_000)));
        }
    }

    /// Steps the lead every 10 ms from `from` until `to`, without the end.
    fn run(lead: &mut OutputLead, from: u32, to: u32, connected: bool, voltages: PackVoltages) {
        for now in (from..to).step_by(10) {
            lead.update(ms(now), connected, voltages);
        }
    }

    #[test]
    fn a_low_output_of_a_connected_pack_is_a_broken_lead() {
        let mut lead = OutputLead::new(INTACT);
        // 100 ms before the check starts, and 50 ms until it is sure.
        run(&mut lead, 0, 150, true, LOW);
        assert_eq!(lead.state(), INTACT);

        assert_eq!(lead.update(ms(150), true, LOW), voltages(LOW.stack, None));
        assert_eq!(lead.state(), BROKEN);
    }

    #[test]
    fn a_lead_at_half_the_stack_voltage_is_not_broken() {
        let mut lead = OutputLead::new(INTACT);
        run(&mut lead, 0, 1_000, true, HALF);
        assert_eq!(lead.update(ms(1_000), true, HALF), HALF);
    }

    /// It reads 0 V with the contactors open, broken or not.
    #[test]
    fn a_lead_is_not_checked_while_the_pack_is_open() {
        let mut lead = OutputLead::new(INTACT);
        run(&mut lead, 0, 1_000, false, LOW);
        // Each close starts the 100 ms again.
        run(&mut lead, 1_000, 1_140, true, LOW);
        run(&mut lead, 1_140, 1_150, false, LOW);
        run(&mut lead, 1_150, 1_300, true, LOW);
        assert_eq!(lead.state(), INTACT);
    }

    #[test]
    fn a_short_dip_or_an_unknown_voltage_is_not_a_broken_lead() {
        for other in [
            HALF,
            voltages(LOW.stack, None),
            voltages(None, LOW.output),
            voltages(None, None),
        ] {
            let mut lead = OutputLead::new(INTACT);
            run(&mut lead, 0, 200, true, HALF);
            for start in (200..2_000).step_by(60) {
                run(&mut lead, start, start + 50, true, LOW);
                run(&mut lead, start + 50, start + 60, true, other);
            }
            assert_eq!(lead.state(), INTACT, "{other:?}");
        }
    }

    /// Neither a new start nor a good reading clears it.
    #[test]
    fn a_stored_fault_hides_the_output_voltage() {
        for stored in [BROKEN, None] {
            let mut lead = OutputLead::new(stored);
            for connected in [false, true] {
                let known = lead.update(ms(1_000), connected, HALF);
                assert_eq!(known, voltages(HALF.stack, None));
            }
            assert_eq!(lead.state(), stored);
        }
    }

    #[test]
    fn a_fault_is_found_without_a_valid_copy_too() {
        let mut lead = OutputLead::new(None);
        run(&mut lead, 0, 160, true, LOW);
        assert_eq!(lead.state(), BROKEN);
    }

    #[test]
    fn a_repair_shows_the_output_voltage_again() {
        let mut lead = OutputLead::new(BROKEN);
        lead.clear();
        assert_eq!(lead.state(), INTACT);
        assert_eq!(lead.update(ms(0), false, HALF), HALF);
    }
}
