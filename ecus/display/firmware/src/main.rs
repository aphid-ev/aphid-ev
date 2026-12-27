//! Driver display firmware, for the development kit STM32U5G9J-DK1.
//!
//! It shows a test pattern on the kit's own screen, to check the clocks and
//! the DSI driver. The log gives the refresh rate each second.
//!
//! Behaviour belongs in the crates under `crates/`. This binary connects it
//! to the peripherals.

#![no_std]
#![no_main]

mod board;
mod kit_panel;
mod screen;

use board::Board;
use defmt::{error, info, warn};
use display_ui::{Rgb565, TestPattern};
use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use screen::{Error, Frame, SIDE, Screen};
use static_cell::ConstStaticCell;
use {defmt_rtt as _, panic_probe as _};

static FRAME: ConstStaticCell<Frame> = ConstStaticCell::new([Rgb565::BLACK; SIDE * SIDE]);

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut board = Board::init();
    info!("display started");

    let frame = FRAME.take();
    TestPattern::new(SIDE).draw(frame);
    let frame: &'static Frame = frame;

    loop {
        let error = match Screen::start(&mut board.screen, frame).await {
            Ok(screen) => {
                info!("screen started");
                watch(screen, frame).await
            }
            Err(error) => error,
        };
        error!("screen failed, starting it again: {}", error);
        Timer::after_secs(1).await;
    }
}

/// Shows `frame` at every refresh and logs the rate, until the refreshes
/// stop.
async fn watch(mut screen: Screen<'_>, frame: &'static Frame) -> Error {
    loop {
        let start = Instant::now();
        let (mut refreshes, mut errors) = (0u32, 0u32);
        while start.elapsed() < Duration::from_secs(1) {
            match screen.show(frame).await {
                Ok(()) => refreshes += 1,
                // A single bad refresh is not worth a restart.
                Err(error @ Error::Ltdc(_)) => {
                    errors += 1;
                    warn!("refresh failed: {}", error);
                }
                Err(error) => return error,
            }
        }
        let millis = start.elapsed().as_millis() as u32;
        // In hundredths, because the target is 59.34 Hz.
        let rate = refreshes * 100_000 / millis;
        info!(
            "{}.{:02} refreshes per second, {} errors",
            rate / 100,
            rate % 100,
            errors
        );
    }
}
