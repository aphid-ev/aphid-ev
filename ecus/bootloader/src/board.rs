//! What sets the boards apart: their node ID, and the pins that a board needs
//! driven while it is in the bootloader.
//!
//! The board is a cargo feature, which also selects the chip. CAN is on the
//! same pins of every board, see [`Can`](crate::can::Can).

use crate::pac::{GPIOA, GPIOB, GPIOC, RCC};
use crate::ticks::Ticks;
use boot_protocol::NodeId;

const BOARDS: usize = cfg!(feature = "vcm-main") as usize
    + cfg!(feature = "vcm-monitor") as usize
    + cfg!(feature = "bms") as usize;
const _: () = assert!(
    BOARDS == 1,
    "select exactly one board feature: vcm-main, vcm-monitor or bms"
);

/// The GPIO ports. Each board uses some of them.
#[allow(dead_code)]
pub struct Ports {
    pub a: GPIOA,
    pub b: GPIOB,
    pub c: GPIOC,
}

pub struct Board {
    pub node: NodeId,
}

impl Board {
    /// The main MCU holds its own supply on. Without POWER_HOLD, on PA8, the
    /// VCM switches off about 90 ms after a reset when the key is off, also in
    /// the middle of an update. See "Power" on the `vcm-electrical` wiki page.
    ///
    /// The pin stays high through the jump, so that the supply does not depend
    /// on how soon the application drives it. GPIOA is therefore not reset.
    #[cfg(feature = "vcm-main")]
    pub fn new(ports: &Ports, rcc: &mut RCC, _ticks: &mut Ticks) -> Self {
        rcc.ahb2enr().modify(|_, w| w.gpioaen().enabled());
        Self::wait_for_port(rcc);
        ports.a.bsrr().write(|w| w.bs8().set_bit());
        ports.a.moder().modify(|_, w| w.moder8().output());

        Self { node: NodeId::VCM }
    }

    /// The monitor holds the main MCU off CAN1 with CAN1_STB, on PB7, which a
    /// pull-up keeps high in reset. The monitor is updated through the main
    /// MCU, so its bootloader drives the pin low to let the main MCU send.
    ///
    /// The main MCU can then send on CAN1 while nobody supervises it. SAFE PWR
    /// stays off, so the contactors cannot close: its pin, PA4, is left alone,
    /// and the board pulls it low. The pin on the reset of the main MCU, PB5,
    /// is left alone too. Holding it would stop the only way to update the
    /// monitor.
    ///
    /// `Can::reset` resets GPIOB before the jump, so the main MCU is off CAN1
    /// again until the application lets it on.
    #[cfg(feature = "vcm-monitor")]
    pub fn new(ports: &Ports, rcc: &mut RCC, _ticks: &mut Ticks) -> Self {
        rcc.ahb2enr().modify(|_, w| w.gpioben().enabled());
        Self::wait_for_port(rcc);
        ports.b.bsrr().write(|w| w.br7().set_bit());
        ports.b.moder().modify(|_, w| w.moder7().output());

        Self {
            node: NodeId::VCM_MONITOR,
        }
    }

    /// Both packs have the same board and the same bootloader. PACK ID, on
    /// PC13, says which pack this is.
    ///
    /// GPIOC is back in its reset state afterwards, so there is nothing to
    /// undo before the jump to the application.
    #[cfg(feature = "bms")]
    pub fn new(ports: &Ports, rcc: &mut RCC, ticks: &mut Ticks) -> Self {
        use boot_protocol::Timeout;

        /// The pull-up on the board charges the filter of PACK ID after a
        /// power-on. Read too early, the rear pack looks like the front one.
        /// See "PACK ID" on the `bms` wiki page.
        const PACK_ID_SETTLE_MS: u32 = 50;

        rcc.ahb2enr().modify(|_, w| w.gpiocen().enabled());
        Self::wait_for_port(rcc);
        ports.c.moder().modify(|_, w| w.moder13().input());

        let mut settle = Timeout::new(PACK_ID_SETTLE_MS);
        while !ticks.poll(&mut settle) {}
        let node = NodeId::from_pack_id(ports.c.idr().read().idr13().bit_is_set());

        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().set_bit());
        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().clear_bit());
        rcc.ahb2enr().modify(|_, w| w.gpiocen().disabled());

        Self { node }
    }

    /// A port ignores a write in the first two cycles of its clock. Reading
    /// the clock enable back takes that long.
    fn wait_for_port(rcc: &RCC) {
        rcc.ahb2enr().read();
    }
}
