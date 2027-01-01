//! What sets the boards apart: their node ID, and the pins that a board needs
//! driven while it is in the bootloader.
//!
//! The board is a cargo feature, which also selects the chip. CAN is on the
//! same pins of every board, see [`Can`](crate::can::Can).

use crate::pac::{GPIOA, GPIOB, GPIOC, RCC};
use crate::ticks::Ticks;
use boot_protocol::NodeId;
#[cfg(not(feature = "vcm-supervisor"))]
use boot_protocol::Timeout;

const BOARDS: usize = cfg!(feature = "vcm-main") as usize
    + cfg!(feature = "vcm-supervisor") as usize
    + cfg!(feature = "bms") as usize;
const _: () = assert!(
    BOARDS == 1,
    "select exactly one board feature: vcm-main, vcm-supervisor or bms"
);

/// How long `Board::sleep` lets go of the supply. The supply is gone well
/// before this: a capacitor holds that of the VCM for about 90 ms.
#[cfg(not(feature = "vcm-supervisor"))]
const SLEEP_MS: u32 = 1000;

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
    /// The wait for **Catch bootloader** after a power-on. The VCM gives a BMS
    /// 500 ms to report after it wakes, so it has to be short.
    #[cfg(not(feature = "vcm-supervisor"))]
    pub const POWER_ON_WINDOW_MS: u32 = boot_protocol::POWER_ON_WINDOW_MS;

    /// The supervisor is reached through the main MCU, which first has to pass
    /// its own wait, start its application and open the gateway.
    #[cfg(feature = "vcm-supervisor")]
    pub const POWER_ON_WINDOW_MS: u32 = boot_protocol::WAKEUP_WINDOW_MS;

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

    /// Lets go of the supply. This returns when the key holds the VCM on, and
    /// the supply is then held again until the next try.
    ///
    /// The VCM does not reset instead, because that would start a valid image.
    /// With the key on it closes the contactors, at a time nobody expects.
    #[cfg(feature = "vcm-main")]
    pub fn sleep(&self, ports: &Ports, ticks: &mut Ticks) {
        ports.a.bsrr().write(|w| w.br8().set_bit());
        Self::wait(ticks, SLEEP_MS);
        ports.a.bsrr().write(|w| w.bs8().set_bit());
    }

    /// The supervisor holds the main MCU off EV-CAN with EV_CAN_STB, on PB7, which a
    /// pull-up keeps high in reset. The supervisor is updated through the main
    /// MCU, so its bootloader drives the pin low to let the main MCU send.
    ///
    /// The main MCU can then send on EV-CAN while nobody supervises it. SAFE PWR
    /// stays off, so the contactors cannot close: its pin, PA4, is left alone,
    /// and the board pulls it low. The pin on the reset of the main MCU, PB5,
    /// is left alone too. Holding it would stop the only way to update the
    /// supervisor.
    ///
    /// `Can::reset` resets GPIOB before the jump, so the main MCU is off EV-CAN
    /// again until the application lets it on.
    #[cfg(feature = "vcm-supervisor")]
    pub fn new(ports: &Ports, rcc: &mut RCC, _ticks: &mut Ticks) -> Self {
        rcc.ahb2enr().modify(|_, w| w.gpioben().enabled());
        Self::wait_for_port(rcc);
        ports.b.bsrr().write(|w| w.br7().set_bit());
        ports.b.moder().modify(|_, w| w.moder7().output());

        Self {
            node: NodeId::VCM_SUPERVISOR,
        }
    }

    /// The main MCU holds the supply of the supervisor, so there is nothing to
    /// let go of.
    #[cfg(feature = "vcm-supervisor")]
    pub fn sleep(&self, _ports: &Ports, _ticks: &mut Ticks) {}

    /// Both packs have the same board and the same bootloader. PACK ID, on
    /// PC13, says which pack this is.
    ///
    /// The CAN transceiver needs EN, on PB6, and STB_N, on PB7, high to use the
    /// bus. `Can::reset` releases both before the jump. The transceiver pulls
    /// them low, which is standby and keeps the supply on.
    ///
    /// GPIOC is back in its reset state afterwards, so there is nothing to
    /// undo before the jump to the application.
    #[cfg(feature = "bms")]
    pub fn new(ports: &Ports, rcc: &mut RCC, ticks: &mut Ticks) -> Self {
        /// The pull-up on the board charges the filter of PACK ID after a
        /// power-on. Read too early, the rear pack looks like the front one.
        /// See "PACK ID" on the `bms` wiki page.
        const PACK_ID_SETTLE_MS: u32 = 50;

        rcc.ahb2enr()
            .modify(|_, w| w.gpioben().enabled().gpiocen().enabled());
        Self::wait_for_port(rcc);
        ports.b.bsrr().write(|w| w.bs6().set_bit().bs7().set_bit());
        ports
            .b
            .moder()
            .modify(|_, w| w.moder6().output().moder7().output());
        ports.c.moder().modify(|_, w| w.moder13().input());

        Self::wait(ticks, PACK_ID_SETTLE_MS);
        let node = NodeId::from_pack_id(ports.c.idr().read().idr13().bit_is_set());

        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().set_bit());
        rcc.ahb2rstr().modify(|_, w| w.gpiocrst().clear_bit());
        rcc.ahb2enr().modify(|_, w| w.gpiocen().disabled());

        Self { node }
    }

    /// Puts the CAN transceiver to sleep, which switches the supply off:
    /// STB_N low with EN high for more than 50 us. Traffic on the bus switches
    /// it on again.
    ///
    /// This returns when a frame has kept the transceiver awake. The bus is
    /// then in use, and the transceiver goes back to normal until the next try.
    #[cfg(feature = "bms")]
    pub fn sleep(&self, ports: &Ports, ticks: &mut Ticks) {
        ports.b.bsrr().write(|w| w.br7().set_bit());
        Self::wait(ticks, SLEEP_MS);
        ports.b.bsrr().write(|w| w.bs7().set_bit());
    }

    #[cfg(not(feature = "vcm-supervisor"))]
    fn wait(ticks: &mut Ticks, ms: u32) {
        let mut timeout = Timeout::new(ms);
        while !ticks.poll(&mut timeout) {}
    }

    /// A port ignores a write in the first two cycles of its clock. Reading
    /// the clock enable back takes that long.
    fn wait_for_port(rcc: &RCC) {
        rcc.ahb2enr().read();
    }
}
