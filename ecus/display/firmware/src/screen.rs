//! Starts the screen and keeps it showing a frame buffer.

use crate::board::ScreenPeripherals;
use crate::kit_panel::KitPanel;
use core::sync::atomic::{Ordering, fence};
use defmt::{Format, info};
use display_ui::Rgb565;
use embassy_stm32::dsihost::panel::DsiPanel;
use embassy_stm32::dsihost::{
    self, DsiColor, DsiHost, DsiHostMode, DsiHostPhyConfig, DsiHostPhyLanes, DsiHostPhyTimings,
    DsiVideoConfig, DsiVideoMode,
};
use embassy_stm32::ltdc::{self, Ltdc, LtdcLayer, LtdcLayerConfig, PixelFormat};
use embassy_stm32::peripherals::{DSIHOST, LTDC};
use embassy_stm32::rcc;
use embassy_time::{Duration, TimeoutError, Timer, with_timeout};

/// The side of the screen in pixels.
pub const SIDE: usize = KitPanel::ACTIVE_WIDTH as usize;

/// One picture for the whole screen, row by row from the top left corner.
pub type Frame = [Rgb565; SIDE * SIDE];

/// Why the screen does not work.
#[derive(Debug, Clone, Copy, Format)]
pub enum Error {
    Dsi(dsihost::Error),
    Ltdc(ltdc::Error),
    /// The DSI or the LTDC did not finish in time.
    Timeout,
}

impl From<dsihost::Error> for Error {
    fn from(error: dsihost::Error) -> Self {
        Self::Dsi(error)
    }
}

impl From<ltdc::Error> for Error {
    fn from(error: ltdc::Error) -> Self {
        Self::Ltdc(error)
    }
}

impl From<TimeoutError> for Error {
    fn from(_: TimeoutError) -> Self {
        Self::Timeout
    }
}

/// The running screen. Making another one starts the LTDC, the DSI and the
/// panel from reset again.
pub struct Screen<'d> {
    ltdc: Ltdc<'d, LTDC, ltdc::DSI>,
    _dsi: DsiHost<'d, DSIHOST>,
}

impl<'d> Screen<'d> {
    /// The panel's start takes about 0.25 s of it.
    const START_TIMEOUT: Duration = Duration::from_secs(2);
    /// Several frames, each of 17 ms.
    const REFRESH_TIMEOUT: Duration = Duration::from_millis(200);

    /// The settings of ST's driver for the kit.
    fn phy() -> DsiHostPhyConfig {
        let mut phy = DsiHostPhyConfig::new(
            DsiHostPhyLanes::Two,
            DsiHostPhyTimings {
                clock_hs2lp: 40,
                clock_lp2hs: 40,
                data_hs2lp: 12,
                data_lp2hs: 23,
            },
        );
        phy.stop_wait_time = 7;
        phy.bta = true;
        // According to the kit's schematic the pins of the clock lane are
        // swapped, but ST's driver does not swap them back. If the screen
        // stays dark, try `true`.
        phy.swap_clock_pins = false;
        phy
    }

    /// Resets the panel and starts it with `frame`. The backlight goes on
    /// when the first refresh has worked.
    pub async fn start(
        peripherals: &'d mut ScreenPeripherals,
        frame: &'static Frame,
    ) -> Result<Self, Error> {
        peripherals.backlight.set_low();
        peripherals.reset.set_low();
        Timer::after_millis(20).await;
        peripherals.reset.set_high();
        Timer::after_millis(150).await;

        let mut dsi = DsiHost::new(
            peripherals.dsi.reborrow(),
            peripherals.tearing_effect.reborrow(),
        );
        let mut ltdc = Ltdc::new(peripherals.ltdc.reborrow());
        ltdc.init(&KitPanel::ltdc_config());
        ltdc.init_layer(
            &LtdcLayerConfig {
                layer: LtdcLayer::Layer1,
                pixel_format: PixelFormat::Rgb565,
                window_x0: 0,
                window_x1: KitPanel::ACTIVE_WIDTH,
                window_y0: 0,
                window_y1: KitPanel::ACTIVE_HEIGHT,
            },
            None,
        );

        let video = DsiVideoConfig {
            mode: DsiVideoMode::Burst,
            color: DsiColor::Rgb888,
            bta: true,
            ..DsiVideoConfig::default()
        };
        with_timeout(
            Self::START_TIMEOUT,
            dsi.start_panel::<KitPanel>(&Self::phy(), &DsiHostMode::Video(video)),
        )
        .await??;
        info!(
            "DSI host version {:#010x}, byte clock {}, pixel clock {}",
            dsi.get_version(),
            rcc::frequency::<DSIHOST>(),
            rcc::frequency::<LTDC>()
        );

        let mut screen = Self { ltdc, _dsi: dsi };
        screen.show(frame).await?;
        peripherals.backlight.set_high();
        Ok(screen)
    }

    /// Shows `frame` from the next refresh on, and returns when that has
    /// begun. After an error the screen may still show the frame before.
    pub async fn show(&mut self, frame: &'static Frame) -> Result<(), Error> {
        // The LTDC reads the memory without the compiler knowing, so what
        // was drawn has to be there first.
        fence(Ordering::Release);
        let address = frame.as_ptr().cast();
        with_timeout(
            Self::REFRESH_TIMEOUT,
            self.ltdc.set_buffer(LtdcLayer::Layer1, address),
        )
        .await??;
        Ok(())
    }
}
