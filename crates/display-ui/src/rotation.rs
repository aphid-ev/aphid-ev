//! The angle of the needle, and the pixels it covers at that angle.

use core::ops::Range;
use display_control::NeedleSpeed;

/// The scale that is printed on `dial.svg`. Change it together with the
/// drawing.
struct Scale;

impl Scale {
    /// The last mark. The needle stops there.
    const MAX: NeedleSpeed = NeedleSpeed::from_metres_per_hour(140_000);
    /// The angles of 0 and of `MAX`, clockwise from straight up.
    const DEGREES: Range<f32> = -120.0..120.0;

    fn degrees(speed: NeedleSpeed) -> f32 {
        let part = speed.min(Self::MAX).as_metres_per_hour() as f32
            / Self::MAX.as_metres_per_hour() as f32;
        Self::DEGREES.start + (Self::DEGREES.end - Self::DEGREES.start) * part
    }
}

/// A rotation around the centre of the screen, clockwise from straight up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rotation {
    sin: f32,
    cos: f32,
}

impl From<NeedleSpeed> for Rotation {
    fn from(speed: NeedleSpeed) -> Self {
        let (sin, cos) = libm::sincosf(Scale::degrees(speed).to_radians());
        Self { sin, cos }
    }
}

impl Rotation {
    /// How the position in the unrotated image changes for each pixel to
    /// the right on the screen.
    pub(crate) fn step(&self) -> (f32, f32) {
        (self.cos, -self.sin)
    }

    /// The position in an unrotated image that is seen at the centre of the
    /// screen's pixel `x`, `y`. The image turns around `pivot`, which is at
    /// the centre of a screen with `side` pixels.
    pub(crate) fn source(&self, x: usize, y: usize, side: usize, pivot: (i32, i32)) -> (f32, f32) {
        let centre = side as f32 / 2.0;
        let (x, y) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
        (
            x * self.cos + y * self.sin + pivot.0 as f32,
            y * self.cos - x * self.sin + pivot.1 as f32,
        )
    }

    /// The columns of row `y` on which an image of `size` can be seen when
    /// it is rotated. A column or two too many, but never one too few.
    pub(crate) fn columns(
        &self,
        y: usize,
        side: usize,
        size: (usize, usize),
        pivot: (i32, i32),
    ) -> Range<usize> {
        let start = self.source(0, y, side, pivot);
        let step = self.step();
        let across = Self::inside(start.0, step.0, size.0);
        let along = Self::inside(start.1, step.1, size.1);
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
