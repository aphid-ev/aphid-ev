//! What several of the tests use.

pub mod memory;

use ecu_core::{Duration, Fraction, Milliamperes, MillinewtonMetres, Speed};
use proptest::prelude::*;
use vcm_control::torque::TorqueParameters;
use vcm_control::torque::battery::Losses;
use vcm_control::torque::driving::DrivingLimits;
use vcm_control::torque::filter::TimeConstants;
use vcm_control::torque::pedal_map::PedalMap;
use vcm_control::torque::regeneration::Regeneration;

prop_compose! {
    /// Parameters within their bounds, which may still break a rule.
    pub fn torque_parameters()(
        [forward, reverse] in [0..=200i16, 0..=200i16],
        [forward_start, forward_end] in [10..=120u16, 10..=120u16],
        [reverse_start, reverse_end] in [5..=30u16, 5..=30u16],
        (drive_start, shape) in (10..=30u16, 0..=100u16),
        [released, braking] in [0..=60i16, 0..=60i16],
        (full, zero) in (5..=20u16, 3..=10u16),
        (growing, falling) in (50..=1_000u32, 10..=50u32),
        (efficiency, dcdc) in (50..=95u16, 0..=20_000i32),
    ) -> TorqueParameters {
        TorqueParameters {
            forward: DrivingLimits {
                maximum: MillinewtonMetres::from_newton_metres(forward),
                limit_start: Speed::from_kmh(forward_start.min(forward_end)),
                limit_end: Speed::from_kmh(forward_start.max(forward_end)),
            },
            reverse: DrivingLimits {
                maximum: MillinewtonMetres::from_newton_metres(reverse),
                limit_start: Speed::from_kmh(reverse_start.min(reverse_end)),
                limit_end: Speed::from_kmh(reverse_start.max(reverse_end)),
            },
            pedal_map: PedalMap {
                drive_start: Fraction::from_percent(drive_start),
                shape: Fraction::from_percent(shape),
            },
            regeneration: Regeneration {
                released: MillinewtonMetres::from_newton_metres(released.min(braking)),
                braking: MillinewtonMetres::from_newton_metres(released.max(braking)),
                full_from: Speed::from_kmh(full),
                zero_below: Speed::from_kmh(zero),
            },
            time_constants: TimeConstants {
                growing: Duration::from_millis(growing),
                falling: Duration::from_millis(falling),
            },
            losses: Losses {
                efficiency: Fraction::from_percent(efficiency),
                dcdc_current: Milliamperes::new(dcdc),
            },
        }
    }
}
