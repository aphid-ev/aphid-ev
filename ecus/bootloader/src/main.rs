#![no_std]
#![no_main]

pub mod app;
mod board;
mod can;
mod crc;
mod flash;
mod ticks;
mod watchdog;

use app::App;
use board::{Board, Ports};
use boot_protocol::{
    BLOCK_TIMEOUT_MS, Block, Command, Error, Frame, IDLE_TIMEOUT_MS, MAX_BLOCK_LEN, ResetCause,
    Timeout, check_program,
};
use can::Can;
use cortex_m_rt::entry;
use crc::Crc;
use flash::{Flash, FlashLayout};
use pac::{PWR, RCC, SCB};
use panic_halt as _;
use ticks::Ticks;
use watchdog::Watchdog;

/// Peripherals for the chip being built for.
///
/// Every module reaches the hardware through this alias, so each build is
/// monomorphic over one chip and nothing has to be generic across them.
/// Supporting another chip is a feature plus a flash layout, not a change to
/// any code that touches peripherals.
#[cfg(feature = "stm32g431cx")]
pub use stm32g4::stm32g431 as pac;
#[cfg(feature = "stm32g491xe")]
pub use stm32g4::stm32g491 as pac;

/// 128K in 2K pages, single bank.
#[cfg(feature = "stm32g431cx")]
const FLASH_LAYOUT: FlashLayout = FlashLayout::new(0x08000000, 0x20000, 2048, BOOTLOADER_SIZE);

/// 512K in 2K pages, single bank: every 512K G491 package (CE, RE, ...),
/// category 4 in RM0440. 256 pages need the eight-bit PNB of category 4.
#[cfg(feature = "stm32g491xe")]
const FLASH_LAYOUT: FlashLayout = FlashLayout::new(0x08000000, 0x80000, 2048, BOOTLOADER_SIZE);

/// Must match the FLASH region in memory.x, and be a whole number of pages
/// on every supported chip.
const BOOTLOADER_SIZE: u32 = 8 * 1024;

enum State {
    Init,
    /// Waiting for **Catch bootloader**. Only entered with an image that has
    /// passed validation in `Init`; nothing writes flash before this state
    /// ends.
    Wait {
        window: Timeout,
    },
    Bootloader,
    /// No command for [`IDLE_TIMEOUT_MS`].
    Sleep,
    /// **Start application** received: validate the image again, since the
    /// programmer has usually just rewritten it.
    Start,
    /// Only entered with an image that has just passed validation.
    Application,
    Erase,
    Write {
        offset: u32,
        len: u16,
        crc: u16,
    },
}

#[entry]
fn main() -> ! {
    let p = pac::Peripherals::take().unwrap();
    let cp = pac::CorePeripherals::take().unwrap();

    let mut rcc = p.RCC;
    let mut pwr = p.PWR;
    let mut ports = Ports {
        a: p.GPIOA,
        b: p.GPIOB,
        c: p.GPIOC,
    };
    let mut scb = cp.SCB;

    let app = App::new(&FLASH_LAYOUT);
    let mut flash = Flash::new(p.FLASH);
    let watchdog = Watchdog::new(p.IWDG);

    let reset_cause = take_reset_cause(&mut rcc);
    init_clock(&mut rcc, &mut pwr, &mut flash);

    let mut ticks = Ticks::new(cp.SYST);
    // Before the rest, since the VCM has little time to hold its supply on.
    let board = Board::new(&ports, &mut rcc, &mut ticks);
    let mut crc = Crc::new(p.CRC, &mut rcc);
    let mut can = Can::new(p.FDCAN, &mut rcc, &mut ports.b, board.node);

    let mut state = State::Init;
    loop {
        state = match state {
            State::Init => state_init(&mut can, &mut ticks, &app, &mut crc, reset_cause),
            State::Wait { window } => state_wait(&mut can, &mut ticks, window),
            State::Bootloader => state_bootloader(&mut can, &mut ticks, &app),
            State::Sleep => {
                board.sleep(&ports, &mut ticks);
                State::Bootloader
            }
            State::Start => state_start(&mut can, &mut ticks, &app, &mut crc),
            State::Application => {
                state_application(can, crc, ticks, watchdog, &mut rcc, &mut scb, app)
            }
            // Both of these answer the programmer, whether they worked or
            // not, so it is never left waiting on a command that finished.
            State::Erase => {
                let result = app.erase(&mut flash).map_err(Error::from);
                respond(&mut can, &mut ticks, result);
                State::Bootloader
            }
            State::Write { offset, len, crc } => {
                let result = state_write(&mut can, &mut ticks, &mut flash, &app, offset, len, crc);
                respond(&mut can, &mut ticks, result);
                State::Bootloader
            }
        };
    }
}

/// Reads what reset the MCU and clears the flags, so that the next reset is
/// not taken for a power-on. Only a power-on or a brown-out sets BORRSTF.
fn take_reset_cause(rcc: &mut RCC) -> ResetCause {
    let power_on = rcc.csr().read().borrstf().is_reset();
    rcc.csr().modify(|_, w| w.rmvf().set_bit());

    if power_on {
        ResetCause::PowerOn
    } else {
        ResetCause::Other
    }
}

fn init_clock(rcc: &mut RCC, pwr: &mut PWR, flash: &mut Flash) {
    // Enable clock for sysconfig and power peripherals
    rcc.apb2enr().modify(|_, w| w.syscfgen().set_bit());
    rcc.apb1enr1().modify(|_, w| w.pwren().set_bit());

    // Enable power boost mode (recomended above 150 MHz)
    pwr.cr5().modify(|_, w| w.r1mode().clear_bit());

    // Set FLASH latency before increasing sysclk
    flash.set_latency(5);

    // Enable the crystal oscillator and wait for it to be stable. The PLL
    // must not start from it before HSERDY is set.
    rcc.cr().modify(|_, w| w.hseon().set_bit());
    while rcc.cr().read().hserdy().is_not_ready() {}

    // Configure PLL with HSE input
    //   PLL Source = HSE (16 MHz)
    //   PLLM = /4
    //   PLLN = *72
    //   PLLR = /2  -> 144 MHz
    //   PLLQ = /6  ->  48 MHz
    // The R and Q outputs are off at reset. Without PLLREN the switch of
    // sysclk below never completes, and without PLLQEN FDCAN has no clock.
    rcc.pllcfgr().modify(|_, w| {
        w.pllsrc()
            .hse()
            .pllm()
            .div4()
            .plln()
            .div72()
            .pllr()
            .div2()
            .pllren()
            .set_bit()
            .pllq()
            .div6()
            .pllqen()
            .set_bit()
    });

    // Enable PLL and wait for it to stabilize
    rcc.cr().modify(|_, w| w.pllon().set_bit());
    while rcc.cr().read().pllrdy().is_not_ready() {}

    // Set all bus prescalers to /1
    rcc.cfgr()
        .modify(|_, w| w.hpre().div1().ppre1().div1().ppre2().div1());

    // Switch sysclock to PLL and wait for it to be switched
    rcc.cfgr().modify(|_, w| w.sw().pll());
    while !rcc.cfgr().read().sws().is_pll() {}
}

/// Sends a **Command response**. A response that cannot be queued is
/// dropped: the programmer times out and asks again.
fn respond(can: &mut Can, ticks: &mut Ticks, result: boot_protocol::Result<()>) {
    can.send(&Frame::response(result), ticks).ok();
}

/// Without a valid image the node stays in the bootloader, so it can still be
/// flashed.
fn state_init(
    can: &mut Can,
    ticks: &mut Ticks,
    app: &App,
    crc: &mut Crc,
    reset_cause: ResetCause,
) -> State {
    let image = app.validate(crc);

    let wakeup = Frame::wakeup(can.node(), &image);
    can.send(&wakeup, ticks).ok();

    match reset_cause.wakeup_window(&image, Board::POWER_ON_WINDOW_MS) {
        Some(window) => State::Wait { window },
        None => State::Bootloader,
    }
}

fn state_wait(can: &mut Can, ticks: &mut Ticks, mut window: Timeout) -> State {
    loop {
        if let Some(frame) = can.receive()
            && frame.is_catch(can.node())
        {
            return State::Bootloader;
        };

        if ticks.poll(&mut window) {
            return State::Application;
        }
    }
}

/// Every command either leaves this state or restarts the idle time, also one
/// that is refused.
fn state_bootloader(can: &mut Can, ticks: &mut Ticks, app: &App) -> State {
    let mut idle = Timeout::new(IDLE_TIMEOUT_MS);

    loop {
        if let Some(frame) = can.receive()
            && let Some(command) = frame.as_command(can.node())
        {
            idle.restart();

            match command {
                Ok(Command::Start) => return State::Start,
                Ok(Command::Erase) => return State::Erase,
                Ok(Command::Program { offset, len, crc }) => {
                    match check_program(offset, len, app.flash.application.len()) {
                        Ok(()) => return State::Write { offset, len, crc },
                        Err(error) => respond(can, ticks, Err(error)),
                    }
                }
                // A command meant for us that we refuse, such as an erase
                // carrying the wrong key.
                Err(error) => respond(can, ticks, Err(error)),
            }
        }

        if ticks.poll(&mut idle) {
            return State::Sleep;
        }
    }
}

/// A valid image is started without a response, as before. An invalid one
/// is refused, and the node stays in the bootloader.
fn state_start(can: &mut Can, ticks: &mut Ticks, app: &App, crc: &mut Crc) -> State {
    match app.validate(crc) {
        Ok(_) => State::Application,
        Err(_) => {
            respond(can, ticks, Err(Error::InvalidImage));
            State::Bootloader
        }
    }
}

/// Collects a block and writes it. A gap of [`BLOCK_TIMEOUT_MS`] between
/// sub-blocks abandons the block, so a programmer that stops partway cannot
/// leave the node deaf to commands.
fn state_write(
    can: &mut Can,
    ticks: &mut Ticks,
    flash: &mut Flash,
    app: &App,
    offset: u32,
    len: u16,
    crc: u16,
) -> boot_protocol::Result<()> {
    let mut block: Block<MAX_BLOCK_LEN> = Block::new(offset, len as usize)?;
    let mut timeout = Timeout::new(BLOCK_TIMEOUT_MS);

    loop {
        if let Some(frame) = can.receive()
            && let Some(sub_block) = frame.as_block_data(can.node())
        {
            timeout.restart();

            if block.insert(&sub_block)? {
                block.validate(crc)?;
                break;
            }
        }

        if ticks.poll(&mut timeout) {
            return Err(Error::Timeout);
        }
    }

    app.write(flash, &block)?;

    Ok(())
}

/// Hands the chip over with every peripheral the bootloader used back in its
/// reset state, except for the supply that `Board` holds on. The clock tree,
/// flash wait states, PWR and SYSCFG stay as `init_clock` set them, as the wiki
/// documents. The watchdog runs from here on, and the application has to feed
/// it.
fn state_application(
    can: Can,
    crc: Crc,
    ticks: Ticks,
    watchdog: Watchdog,
    rcc: &mut RCC,
    scb: &mut SCB,
    app: App,
) -> ! {
    can.reset(rcc);
    crc.reset(rcc);
    ticks.reset();
    watchdog.start();

    app.bootload(scb)
}
