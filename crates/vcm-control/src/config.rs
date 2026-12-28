//! The parameters of the main application.
//!
//! Every parameter has a [`Bounds`](ecu_core::Bounds) with its default, and
//! [`Config::check`] is the one place they are checked. A `Config` reaches the
//! step function only after that check; the parameter store calls it on load
//! and on every write.

use ecu_core::OutOfBounds;

/// The parameters of the main application. It has none yet: the pedal
/// calibration is the first, added with the pedal mapping.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Config {}

impl Config {
    /// Checks every parameter against its bounds, and the rules between
    /// parameters.
    pub fn check(&self) -> Result<(), OutOfBounds> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_config_passes_its_check() {
        assert_eq!(Config::default().check(), Ok(()));
    }
}
