//! A picture that shows what is wrong with a new panel.

use crate::color::{Channels, Rgb565};

/// A test pattern for a round screen.
///
/// - **Quadrants:** red at the top left, green at the top right, blue at the
///   bottom left and grey at the bottom right. Another order means swapped
///   colours or a mirrored picture. Each gets brighter from left to right
///   in even bands. Uneven bands mean that bits of a colour are swapped.
/// - **Ring:** white, along the edge of the round screen. A part that is
///   missing means that the picture is offset or cropped.
/// - **Cross:** white, one pixel on each side of the centre lines.
#[derive(Debug, Clone, Copy)]
pub struct TestPattern {
    side: usize,
}

impl TestPattern {
    /// The width of the ring in pixels.
    const RING: usize = 4;

    /// The pattern for a screen of `side` by `side` pixels.
    pub const fn new(side: usize) -> Self {
        Self { side }
    }

    /// Draws the pattern into `pixels`, row by row from the top left corner.
    /// Pixels after the last row are left as they are.
    pub fn draw(&self, pixels: &mut [Rgb565]) {
        let rows = pixels.chunks_exact_mut(self.side.max(1)).take(self.side);
        for (y, row) in rows.enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = self.color(x, y);
            }
        }
    }

    fn color(&self, x: usize, y: usize) -> Rgb565 {
        // Twice the distance from the centre, which is between two pixels.
        let (dx, dy) = (
            (2 * x + 1).abs_diff(self.side),
            (2 * y + 1).abs_diff(self.side),
        );
        let distance = dx * dx + dy * dy;
        let inside = self.side.saturating_sub(2 * Self::RING);
        if distance > self.side * self.side {
            return Rgb565::BLACK;
        }
        if distance > inside * inside || dx == 1 || dy == 1 {
            return Rgb565::WHITE;
        }

        let half = (self.side / 2).max(1);
        // Rounds up, so that no band is as black as an unlit pixel.
        let level = |max: u32| (x % half) as u32 * max / half as u32 + 1;
        let channels = match (x < half, y < half) {
            (true, true) => Channels::rgb(level(31), 0, 0),
            (false, true) => Channels::rgb(0, level(63), 0),
            (true, false) => Channels::rgb(0, 0, level(31)),
            (false, false) => Channels::rgb(level(31), 2 * level(31), level(31)),
        };
        channels.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 480;

    fn pattern() -> Vec<Rgb565> {
        let mut pixels = vec![Rgb565::BLACK; SIDE * SIDE];
        TestPattern::new(SIDE).draw(&mut pixels);
        pixels
    }

    fn at(pixels: &[Rgb565], x: usize, y: usize) -> u16 {
        pixels[y * SIDE + x].to_bits()
    }

    #[test]
    fn each_quadrant_has_its_colour() {
        let pixels = pattern();
        let (near, far) = (150, 330);

        for (x, y, others) in [
            (near, near, 0x07ff),
            (far, near, 0xf81f),
            (near, far, 0xffe0),
        ] {
            let color = at(&pixels, x, y);
            assert_ne!(color, 0);
            assert_eq!(color & others, 0, "{x}, {y}");
        }
        let grey = at(&pixels, far, far);
        assert_eq!(grey >> 11, grey & 0x1f);
        assert_eq!(grey >> 11, grey >> 6 & 0x1f);
    }

    #[test]
    fn the_ring_touches_every_edge_of_the_screen() {
        let pixels = pattern();
        let (middle, last) = (SIDE / 2, SIDE - 1);

        for (x, y) in [(middle, 0), (middle, last), (0, middle), (last, middle)] {
            assert_eq!(at(&pixels, x, y), 0xffff, "{x}, {y}");
        }
    }

    #[test]
    fn the_corners_outside_the_glass_are_black() {
        let pixels = pattern();
        for (x, y) in [(0, 0), (SIDE - 1, 0), (0, SIDE - 1), (SIDE - 1, SIDE - 1)] {
            assert_eq!(at(&pixels, x, y), 0, "{x}, {y}");
        }
    }

    #[test]
    fn a_quadrant_gets_brighter_to_the_right_through_every_level() {
        let pixels = pattern();
        // Close above the centre line, where the row is longest.
        let reds: Vec<u16> = (4..239).map(|x| at(&pixels, x, 238) >> 11).collect();

        assert!(reds.is_sorted());
        assert!((2..=31).all(|level| reds.contains(&level)));
    }

    #[test]
    fn a_buffer_of_another_size_does_not_panic() {
        for length in [0, 1, SIDE, SIDE * SIDE + 7] {
            TestPattern::new(SIDE).draw(&mut vec![Rgb565::BLACK; length]);
        }
        TestPattern::new(0).draw(&mut [Rgb565::BLACK; 4]);
        TestPattern::new(1).draw(&mut [Rgb565::BLACK; 4]);
    }
}
