use crate::pac::IWDG;

/// The independent watchdog, which resets an application that hangs.
///
/// It cannot be stopped once it runs, and erasing the flash takes longer than
/// it allows. So it starts only as the last step before the jump.
pub struct Watchdog {
    iwdg: IWDG,
}

impl Watchdog {
    pub fn new(iwdg: IWDG) -> Self {
        Self { iwdg }
    }

    /// Starts the watchdog with its reset values: a prescaler of 4 and a reload
    /// of `0xfff`. That is 512 ms with the LSI at 32 kHz, and 482 to 555 ms
    /// over the range of the LSI.
    ///
    /// The application sets its own time. The watchdog ignores that while it
    /// still takes over an earlier one, so nothing but the start is written
    /// here.
    pub fn start(self) {
        self.iwdg.kr().write(|w| w.key().start());
    }
}
