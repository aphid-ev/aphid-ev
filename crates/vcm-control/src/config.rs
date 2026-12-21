//! The parameters of the main application.
//!
//! Every parameter has a [`Bounds`] with its default, and [`Config::check`]
//! is the one place they are checked. A `Config` reaches the step function only
//! after that check; the parameter store calls it on load and on every
//! write.

/// The range a parameter may take, and its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds<T> {
    pub name: &'static str,
    pub min: T,
    pub max: T,
    pub default: T,
}

/// A parameter outside its bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfBounds {
    /// The parameter's name, from its [`Bounds`].
    pub parameter: &'static str,
}

impl<T: PartialOrd + Copy> Bounds<T> {
    /// `value` if it is within the bounds, both ends included.
    pub fn check(&self, value: T) -> Result<T, OutOfBounds> {
        if self.min <= value && value <= self.max {
            Ok(value)
        } else {
            Err(OutOfBounds {
                parameter: self.name,
            })
        }
    }
}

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

    const LIMIT: Bounds<u16> = Bounds {
        name: "test limit",
        min: 10,
        max: 20,
        default: 15,
    };

    #[test]
    fn a_value_within_the_bounds_passes() {
        assert_eq!(LIMIT.check(10), Ok(10));
        assert_eq!(LIMIT.check(LIMIT.default), Ok(15));
        assert_eq!(LIMIT.check(20), Ok(20));
    }

    #[test]
    fn a_value_outside_the_bounds_names_the_parameter() {
        let error = OutOfBounds {
            parameter: "test limit",
        };

        assert_eq!(LIMIT.check(9), Err(error));
        assert_eq!(LIMIT.check(21), Err(error));
    }

    #[test]
    fn the_default_config_passes_its_check() {
        assert_eq!(Config::default().check(), Ok(()));
    }
}
