//! The monitor's fixed limits on the torque request, from the
//! `monitor-firmware` wiki page under "Faulty torque request". They hold for
//! any torque map of the main application.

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
/// How long a limit has to be exceeded before it is a fault.
pub const LIMIT_DELAY: Duration = Duration::from_millis(200);
