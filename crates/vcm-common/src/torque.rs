//! The supervisor's fixed limits on the torque request and on a change of the
//! direction, from the `supervisor-firmware` wiki page. They hold for any
//! parameters of the main application.

use ecu_core::{Duration, MillinewtonMetres};

/// The accelerating torque that is allowed while the pedal is released or a
/// brake switch is closed. The car does not creep, so this only leaves room
/// for the end of the main application's time filter.
pub const CREEP_ALLOWANCE: MillinewtonMetres = MillinewtonMetres::from_newton_metres(10);
/// The torque that is allowed at all, in either direction.
pub const CEILING: MillinewtonMetres = MillinewtonMetres::from_newton_metres(210);
/// Below this speed of the motor, in either direction, the car counts as
/// standing. Torque in either direction is then accelerating.
pub const STANDSTILL_RPM: u16 = 200;
/// Above this speed of the motor, in either direction, a change between D and
/// R is a fault of the main application.
pub const DIRECTION_CHANGE_RPM: u16 = 500;
/// How long a limit has to be exceeded before it is a fault.
pub const LIMIT_DELAY: Duration = Duration::from_millis(200);
