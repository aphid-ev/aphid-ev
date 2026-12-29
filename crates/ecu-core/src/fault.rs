//! The latched fault set: a fault that was raised stays set until it is
//! cleared explicitly, and a clear leaves every fault whose cause is still
//! present.

use core::fmt;
use core::marker::PhantomData;

/// A list of faults, usually a fieldless enum, that a [`FaultSet`] holds,
/// with the reaction to each.
pub trait Fault: Copy + PartialEq + fmt::Debug + 'static {
    /// What the application does about a fault. A more severe reaction
    /// compares greater, so the most severe latched fault decides.
    type Reaction: Ord;

    /// Every fault, each once. At most 64; a longer list does not compile
    /// once a `FaultSet` of it is created:
    ///
    /// ```compile_fail
    /// use ecu_core::{Fault, FaultSet};
    ///
    /// #[derive(Debug, Clone, Copy, PartialEq)]
    /// struct Numbered(u8);
    ///
    /// impl Fault for Numbered {
    ///     type Reaction = ();
    ///     const ALL: &'static [Self] = &[Numbered(0); 65];
    ///
    ///     fn reaction(self) {}
    /// }
    ///
    /// let set = FaultSet::<Numbered>::new();
    /// ```
    const ALL: &'static [Self];

    /// The reaction to this fault, from the unit's fault table.
    fn reaction(self) -> Self::Reaction;
}

/// The faults raised since they were last cleared.
///
/// A fault that is missing from [`Fault::ALL`] cannot have a bit of its
/// own. Raising one still latches: the set is no longer empty, and
/// `contains` answers true for every fault missing from the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FaultSet<F: Fault> {
    bits: u64,
    unlisted: bool,
    _faults: PhantomData<F>,
}

impl<F: Fault> FaultSet<F> {
    const FITS: () = assert!(F::ALL.len() <= 64, "a FaultSet holds at most 64 faults");

    /// A set with no fault.
    pub const fn new() -> Self {
        #[allow(clippy::let_unit_value)]
        let () = Self::FITS;
        Self {
            bits: 0,
            unlisted: false,
            _faults: PhantomData,
        }
    }

    /// A set with only `fault`.
    pub fn only(fault: F) -> Self {
        let mut set = Self::new();
        set.raise(fault);
        set
    }

    /// This set with `fault` added, to build a set in one expression.
    #[must_use]
    pub fn with(mut self, fault: F) -> Self {
        self.raise(fault);
        self
    }

    /// Latches `fault`.
    pub fn raise(&mut self, fault: F) {
        match Self::bit(fault) {
            Some(bit) => self.bits |= bit,
            None => self.unlisted = true,
        }
    }

    /// Latches `fault` when `condition` holds, and leaves the set as it is
    /// otherwise.
    pub fn raise_if(&mut self, fault: F, condition: bool) {
        if condition {
            self.raise(fault);
        }
    }

    /// Latches every fault in `raised`.
    pub fn latch(&mut self, raised: Self) {
        self.bits |= raised.bits;
        self.unlisted |= raised.unlisted;
    }

    /// The faults in either set.
    #[must_use]
    pub fn union(mut self, other: Self) -> Self {
        self.latch(other);
        self
    }

    /// Clears the faults in `request` whose cause has gone. A fault that is
    /// in `active`, the faults whose cause is present now, stays set, so a
    /// fault raised and cleared in the same step is not lost.
    pub fn clear(&mut self, request: Self, active: Self) {
        self.bits &= !(request.bits & !active.bits);
        self.unlisted &= !(request.unlisted && !active.unlisted);
    }

    pub fn contains(&self, fault: F) -> bool {
        match Self::bit(fault) {
            Some(bit) => self.bits & bit != 0,
            None => self.unlisted,
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.bits == 0 && !self.unlisted
    }

    /// The faults in the set, in the order of [`Fault::ALL`]. A fault
    /// missing from that list is not returned.
    pub fn iter(&self) -> impl Iterator<Item = F> + '_ {
        F::ALL.iter().copied().filter(|&fault| self.contains(fault))
    }

    /// The most severe reaction among the faults in the set, or `None`
    /// without a fault. A fault missing from [`Fault::ALL`] has no reaction.
    pub fn reaction(&self) -> Option<F::Reaction> {
        self.iter().map(F::reaction).max()
    }

    fn bit(fault: F) -> Option<u64> {
        let index = F::ALL.iter().position(|&listed| listed == fault)?;
        1u64.checked_shl(u32::try_from(index).ok()?)
    }
}

impl<F: Fault> Default for FaultSet<F> {
    fn default() -> Self {
        Self::new()
    }
}

impl<F: Fault> From<F> for FaultSet<F> {
    fn from(fault: F) -> Self {
        Self::only(fault)
    }
}

impl<F: Fault> fmt::Debug for FaultSet<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut set = f.debug_set();
        set.entries(self.iter());
        if self.unlisted {
            set.entry(&format_args!("<unlisted>"));
        }
        set.finish()
    }
}

#[cfg(feature = "defmt")]
impl<F: Fault + defmt::Format> defmt::Format for FaultSet<F> {
    fn format(&self, f: defmt::Formatter<'_>) {
        defmt::write!(f, "{{");
        for fault in self.iter() {
            defmt::write!(f, " {}", fault);
        }
        if self.unlisted {
            defmt::write!(f, " <unlisted>");
        }
        defmt::write!(f, " }}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum TestFault {
        Interlock,
        LinkLost,
        Accelerator,
        /// Left out of `ALL` on purpose.
        Forgotten,
    }

    impl Fault for TestFault {
        type Reaction = u8;
        const ALL: &'static [Self] = &[Self::Interlock, Self::LinkLost, Self::Accelerator];

        /// Interlock is the most severe.
        fn reaction(self) -> u8 {
            match self {
                Self::Interlock => 2,
                Self::LinkLost | Self::Forgotten => 1,
                Self::Accelerator => 0,
            }
        }
    }

    use TestFault::*;

    #[test]
    fn a_new_set_is_empty() {
        let set = FaultSet::<TestFault>::new();

        assert!(set.is_empty());
        assert!(!set.contains(Interlock));
        assert_eq!(set.iter().count(), 0);
    }

    #[test]
    fn a_raised_fault_stays_until_cleared() {
        let mut set = FaultSet::new();
        set.raise(LinkLost);

        // The cause going away does not clear it.
        set.latch(FaultSet::new());
        assert!(set.contains(LinkLost));

        set.clear(FaultSet::only(LinkLost), FaultSet::new());
        assert!(!set.contains(LinkLost));
        assert!(set.is_empty());
    }

    #[test]
    fn raise_if_only_raises() {
        let mut set = FaultSet::new();
        set.raise_if(Accelerator, true);
        set.raise_if(Accelerator, false);

        assert!(set.contains(Accelerator));
    }

    #[test]
    fn a_clear_leaves_active_faults() {
        let mut set = FaultSet::new();
        set.raise(Interlock);
        set.raise(Accelerator);

        let request = FaultSet::only(Interlock).with(Accelerator);
        set.clear(request, FaultSet::only(Interlock));

        assert!(set.contains(Interlock));
        assert!(!set.contains(Accelerator));
    }

    #[test]
    fn a_clear_leaves_faults_it_does_not_name() {
        let mut set = FaultSet::new();
        set.raise(Interlock);
        set.raise(LinkLost);

        set.clear(FaultSet::only(Interlock), FaultSet::new());

        assert!(!set.contains(Interlock));
        assert!(set.contains(LinkLost));
    }

    /// The step sees the cause and the clear request at once, in either
    /// order. The fault stays.
    #[test]
    fn a_fault_raised_and_cleared_in_the_same_step_stays() {
        let mut raised_first = FaultSet::new();
        let active = FaultSet::only(LinkLost);
        raised_first.latch(active);
        raised_first.clear(FaultSet::only(LinkLost), active);
        assert!(raised_first.contains(LinkLost));

        let mut cleared_first = FaultSet::new();
        cleared_first.clear(FaultSet::only(LinkLost), active);
        cleared_first.latch(active);
        assert!(cleared_first.contains(LinkLost));
    }

    #[test]
    fn iter_follows_the_order_of_the_list() {
        let mut set = FaultSet::new();
        set.raise(Accelerator);
        set.raise(Interlock);

        let mut faults = set.iter();
        assert_eq!(faults.next(), Some(Interlock));
        assert_eq!(faults.next(), Some(Accelerator));
        assert_eq!(faults.next(), None);
    }

    #[test]
    fn an_unlisted_fault_still_latches() {
        let mut set = FaultSet::new();
        set.raise(Forgotten);

        assert!(!set.is_empty());
        assert!(set.contains(Forgotten));
        assert!(!set.contains(Interlock));
        assert_eq!(format!("{set:?}"), "{<unlisted>}");

        set.clear(FaultSet::only(Forgotten), FaultSet::only(Forgotten));
        assert!(set.contains(Forgotten));
        set.clear(FaultSet::only(Forgotten), FaultSet::new());
        assert!(set.is_empty());
    }

    #[test]
    fn the_most_severe_fault_decides_the_reaction() {
        assert_eq!(FaultSet::<TestFault>::new().reaction(), None);
        let set = FaultSet::only(Accelerator).with(LinkLost);
        assert_eq!(set.reaction(), Some(1));
        assert_eq!(set.with(Interlock).reaction(), Some(2));
    }

    #[test]
    fn debug_lists_the_faults() {
        let set = FaultSet::only(Interlock).with(Accelerator);

        assert_eq!(format!("{set:?}"), "{Interlock, Accelerator}");
    }

    /// 64 faults use every bit.
    #[test]
    fn sixty_four_faults_fit() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        struct Numbered(u8);

        const ALL: [Numbered; 64] = {
            let mut all = [Numbered(0); 64];
            let mut i = 0;
            while i < 64 {
                all[i] = Numbered(i as u8);
                i += 1;
            }
            all
        };

        impl Fault for Numbered {
            type Reaction = ();
            const ALL: &'static [Self] = &ALL;

            fn reaction(self) {}
        }

        let mut set = FaultSet::new();
        set.raise(Numbered(63));
        assert!(set.contains(Numbered(63)));
        assert!(!set.contains(Numbered(62)));
        assert!(!set.contains(Numbered(0)));

        for &fault in ALL.iter() {
            set.raise(fault);
        }
        assert_eq!(set.iter().count(), 64);
    }
}
