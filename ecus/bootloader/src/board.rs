//! What sets apart the boards that share a chip: their node ID.
//!
//! The board is a cargo feature, which also selects the chip.

use crate::pac::{GPIOC, RCC};
use crate::ticks::Ticks;
use boot_protocol::NodeId;

const BOARDS: usize = cfg!(feature = "vcm-main") as usize
    + cfg!(feature = "vcm-monitor") as usize
    + cfg!(feature = "bms") as usize;
const _: () = assert!(
    BOARDS == 1,
    "select exactly one board feature: vcm-main, vcm-monitor or bms"
);

pub struct Board {
    pub node: NodeId,
}

impl Board {
    /// The two MCUs of the VCM have a fixed node ID each.
    #[cfg(not(feature = "bms"))]
    pub fn new(_gpioc: GPIOC, _rcc: &mut RCC, _ticks: &mut Ticks) -> Self {
        let node = if cfg!(feature = "vcm-main") {
            NodeId::VCM
        } else {
            NodeId::VCM_MONITOR
        };

        Self { node }
    }

    /// Both packs have the same board and the same bootloader. PACK ID, on
    /// PC13, says which pack this is.
    ///
    /// GPIOC is back in its reset state afterwards, so there is nothing to
    /// undo before the jump to the application.
    #[cfg(feature = "bms")]
    pub fn new(gpioc: GPIOC, rcc: &mut RCC, ticks: &mut Ticks) -> Self {
        use boot_protocol::Timeout;

        /// The pull-up on the board charges the filter of PACK ID after a
        /// power-on. Read too early, the rear pack looks like the front one.
        /// See "PACK ID" on the `bms` wiki page.
        const PACK_ID_SETTLE_MS: u32 = 50;

        rcc.ahb2enr().modify(|_, w| w.gpiocen().enabled());
        // The port ignores a write in the first two cycles of its clock.
        // Reading the register back takes that long.
        rcc.ahb2enr().read();
        gpioc.moder().modify(|_, w| w.moder13().input());

        let mut settle = Timeout::new(PACK_ID_SETTLE_MS);
        while !ticks.poll(&mut settle) {}
        let node = NodeId::from_pack_id(gpioc.idr().read().idr13().bit_is_set());

        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().set_bit());
        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().clear_bit());
        rcc.ahb2enr().modify(|_, w| w.gpiocen().disabled());

        Self { node }
    }
}
