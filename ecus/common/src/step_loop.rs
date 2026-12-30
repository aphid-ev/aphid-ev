use ecu_core::{Application, Instant, Vital, Vitals};
use embassy_stm32::Peri;
use embassy_stm32::pac::DBGMCU;
use embassy_stm32::peripherals::IWDG;
use embassy_stm32::wdg::IndependentWatchdog;
use embassy_time::{Duration, Ticker};

use crate::Clock;

/// The period of the step, the same for every application.
const STEP_PERIOD: Duration = Duration::from_millis(10);

/// How long after the last feeding the watchdog resets the MCU. Until then
/// a hung MCU holds its outputs. A BMS opens its contactors after the same
/// time without commands from the VCM.
///
/// The watchdog has its own oscillator, which is not exact, so the time
/// varies by several percent.
pub const WATCHDOG_TIMEOUT: Duration = Duration::from_millis(100);

/// The connection between an application and the peripherals of its board.
///
/// The methods are not `async`, so no other task runs during a step. What
/// takes time, such as receiving a frame, is done by other tasks, which
/// leave their results for the next step. A short wait, such as for an ADC, is
/// fine: the watchdog resets the MCU if it never ends.
pub trait Io<A: Application> {
    /// The snapshot for the step at `now`.
    fn inputs(&mut self, now: Instant) -> A::Inputs;

    /// The parameters for the step, already checked against their bounds.
    fn config(&self) -> &A::Config;

    /// Applies all of the outputs.
    fn apply(&mut self, outputs: A::Outputs);
}

/// Steps the application every 10 ms and feeds the watchdog. Nothing else
/// feeds it.
pub struct StepLoop<A, I, const N: usize> {
    application: A,
    io: I,
    vitals: [&'static Vital; N],
    watchdog: IndependentWatchdog<'static, IWDG>,
}

impl<A: Application, I: Io<A>, const N: usize> StepLoop<A, I, N> {
    /// `vitals` are the other tasks that must not stop. The watchdog is fed
    /// only while each of them keeps reporting.
    ///
    /// The watchdog does not run until [`run`](Self::run), unless the
    /// bootloader has started it.
    pub fn new(
        watchdog: Peri<'static, IWDG>,
        application: A,
        io: I,
        vitals: [&'static Vital; N],
    ) -> Self {
        // A breakpoint or a panic with a debugger attached halts the core.
        // Without this the watchdog would reset the MCU before the debugger
        // has read anything. It changes nothing while the core runs.
        DBGMCU.apb1lfzr().modify(|w| w.set_iwdg(true));

        Self {
            application,
            io,
            vitals,
            watchdog: IndependentWatchdog::new(watchdog, WATCHDOG_TIMEOUT.as_micros() as u32),
        }
    }

    /// Starts the watchdog and runs the application until the next reset.
    pub async fn run(mut self) -> ! {
        let mut vitals = Vitals::new(Clock::now(), self.vitals);
        let mut ticker = Ticker::every(STEP_PERIOD);

        // Changes nothing if the bootloader has already started the watchdog.
        // The new time takes effect at the first feeding after the watchdog
        // has taken it over, which is within the first steps.
        self.watchdog.unleash();
        loop {
            let now = Clock::now();
            let inputs = self.io.inputs(now);
            let outputs = self.application.step(now, &inputs, self.io.config());
            self.io.apply(outputs);
            // Last, so that a step that hangs anywhere above is not fed for.
            if vitals.may_feed(now) {
                self.watchdog.pet();
            }
            ticker.next().await;
        }
    }
}
