//! Starts the screen and changes between the two pictures.

use crate::board::ScreenPeripherals;
use crate::kit_panel::KitPanel;
use core::sync::atomic::{Ordering, fence};
use defmt::{Format, info};
use display_control::View;
use display_ui::assets::ROUND_480;
use display_ui::{Picture, Rgb565};
use embassy_stm32::dsihost::panel::DsiPanel;
use embassy_stm32::dsihost::{
    self, DsiColor, DsiHost, DsiHostMode, DsiHostPhyConfig, DsiHostPhyLanes, DsiHostPhyTimings,
    DsiVideoConfig, DsiVideoMode,
};
use embassy_stm32::gpio::Output;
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

/// The two pictures: the LTDC reads one while the other is drawn.
pub struct Frames {
    shown: Picture<&'static mut Frame>,
    hidden: Picture<&'static mut Frame>,
}

impl Frames {
    /// Draws a dial without a needle in both. `None` if the dial is made for
    /// another size of screen.
    pub fn new(shown: &'static mut Frame, hidden: &'static mut Frame) -> Option<Self> {
        Some(Self {
            shown: Picture::new(shown, &ROUND_480)?,
            hidden: Picture::new(hidden, &ROUND_480)?,
        })
    }

    /// The picture to start the screen with.
    pub fn shown(&self) -> &Frame {
        self.shown.buffer()
    }

    /// Draws `view` in the hidden picture.
    pub fn draw(&mut self, view: &View) {
        self.hidden.draw(view);
    }
}

/// The running screen. It goes dark when it is dropped, and making another
/// one starts the LTDC, the DSI and the panel from reset again.
pub struct Screen<'d> {
    ltdc: Ltdc<'d, LTDC, ltdc::DSI>,
    _dsi: DsiHost<'d, DSIHOST>,
    backlight: &'d mut Output<'static>,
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

    /// Resets the panel and starts it with `frame`, which has to stay in its
    /// place while the screen runs. The backlight goes on when the first
    /// refresh has worked.
    pub async fn start(
        peripherals: &'d mut ScreenPeripherals,
        frame: &Frame,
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

        let mut screen = Self {
            ltdc,
            _dsi: dsi,
            backlight: &mut peripherals.backlight,
        };
        screen.refresh(frame).await?;
        screen.backlight.set_high();
        Ok(screen)
    }

    /// Turns the backlight on or off. The screen goes on refreshing.
    pub fn set_backlight(&mut self, on: bool) {
        self.backlight.set_level(on.into());
    }

    /// The time between two refreshes.
    pub fn refresh_period(&self) -> core::time::Duration {
        const LINES: u16 =
            KitPanel::ACTIVE_HEIGHT + KitPanel::VSYNC + KitPanel::VBP + KitPanel::VFP;
        let pixels = u32::from(KitPanel::HLINE_TOTAL) * u32::from(LINES);
        core::time::Duration::from_secs(1) * pixels / rcc::frequency::<LTDC>().0
    }

    /// Shows the hidden picture from the next refresh on and waits for it.
    /// Then the other picture is the hidden one, which the LTDC no longer
    /// reads. Returns the number of FIFO underruns on the way.
    ///
    /// After an error it is not known which picture the LTDC reads. Drop the
    /// screen before drawing again.
    pub async fn show_hidden(&mut self, frames: &mut Frames) -> Result<u32, Error> {
        let underruns = self.refresh(frames.hidden.buffer()).await?;
        core::mem::swap(&mut frames.shown, &mut frames.hidden);
        Ok(underruns)
    }

    /// Waits until the LTDC reads `frame`, and returns the number of FIFO
    /// underruns until then.
    async fn refresh(&mut self, frame: &Frame) -> Result<u32, Error> {
        // The LTDC reads the memory without the compiler knowing, so what
        // was drawn has to be there first.
        fence(Ordering::Release);
        let address = frame.as_ptr().cast();

        let mut underruns = 0;
        with_timeout(Self::REFRESH_TIMEOUT, async {
            loop {
                match self.ltdc.set_buffer(LtdcLayer::Layer1, address).await {
                    Ok(()) => return Ok(underruns),
                    // The LTDC may or may not have taken the address, so ask
                    // again. The pause lets the timeout end a series of
                    // these.
                    Err(ltdc::Error::FifoUnderrun) => {
                        underruns += 1;
                        Timer::after_millis(1).await;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        })
        .await?
    }
}

impl Drop for Screen<'_> {
    fn drop(&mut self) {
        self.backlight.set_low();
        self.ltdc.disable();
    }
}
