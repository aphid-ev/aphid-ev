use ecu_core::Instant;
use embassy_stm32::rcc::{
    Hse, HseMode, Pll, PllMul, PllPreDiv, PllQDiv, PllRDiv, PllSource, Sysclk, mux,
};
use embassy_stm32::time::Hertz;

/// The clocks of an ECU.
pub struct Clock;

impl Clock {
    /// The configuration for `embassy_stm32::init`: 144 MHz for the system
    /// and the ADCs, which divide it to 36 MHz, and 48 MHz for FDCAN, from the
    /// 16 MHz crystal of the boards.
    ///
    /// With another crystal the clocks are wrong. The 24 MHz of a Nucleo
    /// board would give 216 MHz, above the 170 MHz the MCU allows.
    pub fn config() -> embassy_stm32::Config {
        let mut config = embassy_stm32::Config::default();
        config.rcc.hse = Some(Hse {
            freq: Hertz(16_000_000),
            mode: HseMode::Oscillator,
        });
        config.rcc.pll = Some(Pll {
            source: PllSource::HSE,
            prediv: PllPreDiv::DIV4,
            mul: PllMul::MUL72,
            divp: None,
            divq: Some(PllQDiv::DIV6), // 48 MHz
            divr: Some(PllRDiv::DIV2), // 144 MHz
        });
        config.rcc.sys = Sysclk::PLL1_R;
        // The same as in the bootloader and the CAN/USB interface.
        config.rcc.boost = true;
        config.rcc.mux.fdcansel = mux::Fdcansel::PLL1_Q;
        // After a reset the ADCs have no clock, and their driver panics.
        config.rcc.mux.adc12sel = mux::Adcsel::SYS;
        config
    }

    /// The time since start, as the applications count it.
    pub fn now() -> Instant {
        // The low 32 bits: `Instant` handles the wrap.
        Instant::from_millis(embassy_time::Instant::now().as_millis() as u32)
    }
}
