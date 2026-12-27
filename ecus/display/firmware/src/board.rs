//! The board this firmware runs on: ST's development kit STM32U5G9J-DK1.
//! No other board is supported.
//!
//! This is the only module that names pins. Everything else gets its
//! peripherals from [`Board`].
//!
//! | Signal | Pin | Notes |
//! | --- | --- | --- |
//! | Panel reset | PD5 | low = reset |
//! | Backlight | PI6 | high = on |
//! | Tearing effect | PF11 | input of the DSI host, not used in video mode |
//! | HSE | PH0 / PH1 | 16 MHz crystal |

use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::icache::Icache;
use embassy_stm32::peripherals::{DSIHOST, LTDC, PF11};
use embassy_stm32::time::Hertz;
use embassy_stm32::{Config, Peri, bind_interrupts, dsihost, ltdc};

bind_interrupts!(struct Irqs {
    LTDC => ltdc::InterruptHandler<LTDC>;
    DSI => dsihost::InterruptHandler<DSIHOST>;
});

/// The peripherals of the board, named by what they do.
pub struct Board {
    pub screen: ScreenPeripherals,
}

/// What the kit's own screen is connected to.
pub struct ScreenPeripherals {
    pub ltdc: Peri<'static, LTDC>,
    pub dsi: Peri<'static, DSIHOST>,
    pub tearing_effect: Peri<'static, PF11>,
    pub reset: Output<'static>,
    pub backlight: Output<'static>,
}

impl Board {
    /// Starts the clocks and takes the peripherals. The screen is dark and
    /// held in reset.
    pub fn init() -> Self {
        let p = embassy_stm32::init(Self::config());
        Icache::new(p.ICACHE).enable();

        Self {
            screen: ScreenPeripherals {
                ltdc: p.LTDC,
                dsi: p.DSIHOST,
                tearing_effect: p.PF11,
                reset: Output::new(p.PD5, Level::Low, Speed::Low),
                backlight: Output::new(p.PI6, Level::Low, Speed::Low),
            },
        }
    }

    /// The clocks, all from the 16 MHz crystal, which the DSI needs.
    ///
    /// | Clock | Frequency |
    /// | --- | --- |
    /// | System | 160 MHz |
    /// | DSI lane | 500 MHz, so 62.5 MHz for each byte |
    /// | Pixel | 15.625 MHz, which gives 59.3 frames per second |
    fn config() -> Config {
        use embassy_stm32::rcc::*;

        let mut config = embassy_stm32::Config::default();
        config.rcc.hse = Some(Hse {
            freq: Hertz::mhz(16),
            mode: HseMode::Oscillator,
        });
        config.rcc.pll1 = Some(Pll {
            source: PllSource::Hse,
            prediv: PllPreDiv::Div1,
            mul: PllMul::Mul10,
            fracn: None,
            divp: None,
            divq: None,
            divr: Some(PllDiv::Div1), // 160 MHz
        });
        config.rcc.sys = Sysclk::Pll1R;
        config.rcc.pll3 = Some(Pll {
            source: PllSource::Hse,
            prediv: PllPreDiv::Div4,
            mul: PllMul::Mul125, // 500 MHz
            fracn: None,
            // The byte clock of the DSI until its own PLL runs.
            divp: Some(PllDiv::Div8), // 62.5 MHz
            divq: None,
            divr: Some(PllDiv::Div32), // 15.625 MHz
        });
        config.rcc.mux.ltdcsel = mux::Ltdcsel::Pll3R;
        config.rcc.dsi = Some(DsiHostPllConfig::new(125, 4, 2)); // 500 MHz
        config
    }
}
