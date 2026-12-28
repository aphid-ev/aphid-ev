//! Driver display firmware, for the development kit STM32U5G9J-DK1.
//!
//! It shows a test pattern for five seconds and then the dial, with messages
//! from the demo in place of CAN2. The log says once a second whether the
//! drawing keeps up with the screen.
//!
//! Behaviour belongs in the crates under `crates/`. This binary connects it
//! to the peripherals.

#![no_std]
#![no_main]

mod board;
mod kit_panel;
mod screen;

use board::{Board, ScreenPeripherals};
use can2::Message;
use core::cell::Cell;
use defmt::{error, info, unwrap, warn};
use display_control::demo::Demo;
use display_control::{Display, Distance, Inputs, View};
use display_ui::{Refreshes, Rgb565, TestPattern};
use ecu_core::Application;
use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant, Ticker, Timer};
use screen::{Error, Frame, Frames, SIDE, Screen};
use static_cell::ConstStaticCell;
use {defmt_rtt as _, panic_probe as _};

static FRAMES: ConstStaticCell<[Frame; 2]> =
    ConstStaticCell::new([[Rgb565::BLACK; SIDE * SIDE]; 2]);

/// What the application last decided to show.
static VIEW: Mutex<CriticalSectionRawMutex, Cell<View>> = Mutex::new(Cell::new(View::Off));

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut board = Board::init();
    info!("display started");

    let [first, second] = FRAMES.take();
    show_pattern(&mut board.screen, first).await;

    // Neither can fail: the dial has the size of the kit's screen, and the
    // task is started once.
    let mut frames = unwrap!(Frames::new(first, second));
    spawner.spawn(unwrap!(application()));

    loop {
        let error = match Screen::start(&mut board.screen, frames.shown()).await {
            Ok(screen) => show_dial(screen, &mut frames).await,
            Err(error) => error,
        };
        error!("screen failed, starting it again: {}", error);
        Timer::after_secs(1).await;
    }
}

/// Runs the application every 10 ms on the messages of the demo.
#[embassy_executor::task]
async fn application() {
    let now = || ecu_core::Instant::from_millis(Instant::now().as_millis() as u32);
    let mut demo = Demo::new(now());
    // The kit has no FRAM, so the odometer starts from zero.
    let mut display = Display::new(now(), Some(Distance::ZERO));
    let mut ticker = Ticker::every(Duration::from_millis(10));

    loop {
        let now = now();
        // The kit has no input for the turn signal lamp.
        let mut inputs = Inputs {
            turn_signal: demo.turn_signal(now),
            ..Inputs::default()
        };
        for frame in demo.frames(now) {
            match Message::decode(frame.id, &frame.data) {
                Ok((message, counter)) => inputs.receive(message, counter),
                Err(_) => warn!("the demo made an invalid frame {:#x}", frame.id),
            }
        }
        let outputs = display.step(now, &inputs, &());
        // The kit has no transceiver that could switch it off, so
        // `outputs.sleep` is not used.
        VIEW.lock(|view| view.set(outputs.view));
        ticker.next().await;
    }
}

/// Shows the test pattern long enough to look at it.
async fn show_pattern(peripherals: &mut ScreenPeripherals, frame: &mut Frame) {
    TestPattern::new(SIDE).draw(frame);
    match Screen::start(peripherals, frame).await {
        Ok(_screen) => {
            info!("test pattern");
            Timer::after_secs(5).await;
        }
        Err(error) => error!("no test pattern: {}", error),
    }
}

/// Draws and shows a new picture for every refresh, until the screen fails.
async fn show_dial(mut screen: Screen<'_>, frames: &mut Frames) -> Error {
    info!("dial");
    let mut refreshes = Refreshes::new(screen.refresh_period());
    let mut last = Instant::now();
    loop {
        let view = VIEW.lock(|view| view.get());
        let start = Instant::now();
        frames.draw(&view);
        let drawing = start.elapsed();

        let underruns = match screen.show_hidden(frames).await {
            Ok(underruns) => underruns,
            Err(error) => return error,
        };
        screen.set_backlight(view != View::Off);
        let now = Instant::now();
        let summary = refreshes.record((now - last).into(), drawing.into(), underruns);
        last = now;

        if let Some(summary) = summary {
            info!(
                "{}.{:02} Hz, drawing {} us on average. Since the start: longest {} us, {} refreshes missed, {} underruns",
                summary.centihertz / 100,
                summary.centihertz % 100,
                summary.average_draw.as_micros() as u32,
                summary.longest_draw.as_micros() as u32,
                summary.missed,
                summary.underruns
            );
        }
    }
}
