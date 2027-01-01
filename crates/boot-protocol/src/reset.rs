//! How long a node waits for **Catch bootloader** after a reset.

use crate::{ImageError, SemVer, Timeout};

/// The wait after any reset but a power-on.
pub const WAKEUP_WINDOW_MS: u32 = 500;

/// The wait after a power-on of an ECU that others wait for. The programming
/// device repeats **Catch bootloader** often enough to hit it.
pub const POWER_ON_WINDOW_MS: u32 = 50;

/// What reset the node, as far as the bootloader cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCause {
    /// The supply came on, or dipped below the brown-out level.
    PowerOn,
    /// Software, a watchdog, the reset pin or anything else.
    Other,
}

impl ResetCause {
    /// How long the node waits before it starts its application, where
    /// `power_on_ms` is the wait of the board after a power-on. `None` without
    /// a valid image: the node then stays in the bootloader.
    pub fn wakeup_window(
        self,
        image: &Result<SemVer, ImageError>,
        power_on_ms: u32,
    ) -> Option<Timeout> {
        image.as_ref().ok()?;

        Some(Timeout::new(match self {
            Self::PowerOn => power_on_ms,
            Self::Other => WAKEUP_WINDOW_MS,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: Result<SemVer, ImageError> = Ok(SemVer {
        major: 1,
        minor: 2,
        patch: 3,
    });

    #[test]
    fn a_power_on_gives_the_wait_of_the_board() {
        for ms in [POWER_ON_WINDOW_MS, WAKEUP_WINDOW_MS] {
            assert_eq!(
                ResetCause::PowerOn.wakeup_window(&VALID, ms),
                Some(Timeout::new(ms))
            );
        }
    }

    /// An application that hangs is reset by the watchdog, and this is the
    /// time to catch it in.
    #[test]
    fn any_other_reset_gives_the_long_wait() {
        assert_eq!(
            ResetCause::Other.wakeup_window(&VALID, POWER_ON_WINDOW_MS),
            Some(Timeout::new(500))
        );
    }

    #[test]
    fn without_a_valid_image_the_node_stays_in_the_bootloader() {
        for cause in [ResetCause::PowerOn, ResetCause::Other] {
            for error in [
                ImageError::Missing,
                ImageError::Length,
                ImageError::Checksum,
            ] {
                assert_eq!(cause.wakeup_window(&Err(error), POWER_ON_WINDOW_MS), None);
            }
        }
    }
}
