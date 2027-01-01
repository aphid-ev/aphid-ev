//! The angles of the needles, and the pixels they cover at an angle.

use crate::assets::Needle;
use aphid_can::StateOfCharge;
use core::ops::Range;
use display_control::NeedleSpeed;

/// A scale that is printed on `dial.svg`, with angles in degrees clockwise
/// from straight up. Change it together with the drawing.
struct Scale {
    zero: f32,
    full: f32,
}

impl Scale {
    const SPEED: Self = Self {
        zero: -120.0,
        full: 120.0,
    };
    /// The last mark of the speed. The needle stops there.
    const MAX_SPEED: NeedleSpeed = NeedleSpeed::from_metres_per_hour(140_000);
    /// The needle points down, so it goes from left to right with a falling
    /// angle.
    const BATTERY: Self = Self {
        zero: 230.0,
        full: 130.0,
    };

    /// The rotation at `part` of the way from zero to full.
    fn at(&self, part: f32) -> Rotation {
        let degrees = self.zero + (self.full - self.zero) * part;
        let (sin, cos) = libm::sincosf(degrees.to_radians());
        Rotation { sin, cos }
    }
}

/// A rotation of a needle, clockwise from straight up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rotation {
    sin: f32,
    cos: f32,
}

impl From<NeedleSpeed> for Rotation {
    fn from(speed: NeedleSpeed) -> Self {
        let max = Scale::MAX_SPEED;
        let speed = speed.min(max).as_metres_per_hour() as f32;
        Scale::SPEED.at(speed / max.as_metres_per_hour() as f32)
    }
}

impl From<StateOfCharge> for Rotation {
    fn from(charge: StateOfCharge) -> Self {
        let [charge, full] = [charge, StateOfCharge::FULL].map(|c| f32::from(c.as_half_percent()));
        Scale::BATTERY.at(charge / full)
    }
}

impl Rotation {
    /// How the position in the unrotated image changes for each pixel to
    /// the right on the screen.
    pub(crate) fn step(&self) -> (f32, f32) {
        (self.cos, -self.sin)
    }

    /// The position in the unrotated image of `needle` that is seen at the
    /// centre of the screen's pixel `x`, `y`.
    pub(crate) fn source(&self, x: usize, y: usize, needle: &Needle) -> (f32, f32) {
        let (pivot, centre) = (needle.pivot(), needle.centre());
        let x = x as f32 + 0.5 - centre.0 as f32;
        let y = y as f32 + 0.5 - centre.1 as f32;
        (
            x * self.cos + y * self.sin + pivot.0 as f32,
            y * self.cos - x * self.sin + pivot.1 as f32,
        )
    }

    /// The columns of row `y` on which `needle` can be seen, on a screen
    /// that is `side` pixels wide. A column or two too many, but never one
    /// too few.
    pub(crate) fn columns(&self, y: usize, side: usize, needle: &Needle) -> Range<usize> {
        let start = self.source(0, y, needle);
        let step = self.step();
        let across = Self::inside(start.0, step.0, needle.image().width());
        let along = Self::inside(start.1, step.1, needle.image().height());
        let (first, last) = (across.start.max(along.start), across.end.min(along.end));
        if first > last || last < 0.0 {
            return 0..0;
        }
        // The casts round toward zero and stop at the limits of usize.
        first as usize..(last as usize).saturating_add(2).min(side)
    }

    /// The columns for which `start + column * step` is inside an image of
    /// `size` pixels, or within one pixel of it, where its edge is blended.
    fn inside(start: f32, step: f32, size: usize) -> Range<f32> {
        let (low, high) = (-1.0, size as f32 + 1.0);
        if step.abs() < 1e-6 {
            return if (low..=high).contains(&start) {
                f32::MIN..f32::MAX
            } else {
                f32::MAX..f32::MIN
            };
        }
        let (a, b) = ((low - start) / step, (high - start) / step);
        a.min(b)..a.max(b)
    }
}
