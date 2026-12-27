//! A frame buffer and the drawing into it.

use crate::assets::{Assets, Needle};
use crate::color::{Channels, Rgb565};
use crate::rotation::Rotation;
use core::ops::Range;
use display_control::{NeedleSpeed, View};

/// A frame buffer that holds a drawn view.
///
/// With two buffers in turn, the one to draw in is two frames old. Each
/// `Picture` therefore remembers the needle that it holds, and replaces
/// only that.
#[derive(Debug)]
pub struct Picture<P> {
    pixels: P,
    assets: &'static Assets,
    needle: Option<NeedleSpeed>,
}

impl<P: AsRef<[Rgb565]> + AsMut<[Rgb565]>> Picture<P> {
    /// Draws a dial without a needle into `pixels`. `None` if they are not
    /// exactly one screen of `assets`.
    pub fn new(mut pixels: P, assets: &'static Assets) -> Option<Self> {
        let dial = assets.dial.pixels();
        if pixels.as_ref().len() != dial.len() {
            return None;
        }
        pixels.as_mut().copy_from_slice(dial);

        Some(Self {
            pixels,
            assets,
            needle: None,
        })
    }

    /// The pixels, row by row from the top left corner.
    pub fn pixels(&self) -> &[Rgb565] {
        self.pixels.as_ref()
    }

    /// What the pixels are stored in.
    pub const fn buffer(&self) -> &P {
        &self.pixels
    }

    /// Changes the picture to `view`. A view without a speed has no needle,
    /// so that it cannot be taken for a car that stands still. For
    /// [`View::Off`] the backlight has to be turned off: the dial stays in
    /// the pixels.
    pub fn draw(&mut self, view: &View) {
        let needle = match view {
            View::Driving(driving) => Some(driving.speed),
            View::Off | View::Blank { .. } | View::Charging(_) => None,
        };
        if needle == self.needle {
            return;
        }
        if let Some(old) = self.needle {
            self.erase_needle(old.into());
        }
        if let Some(new) = needle {
            self.draw_needle(new.into());
        }
        self.needle = needle;
    }

    /// Puts the dial back where the needle was.
    fn erase_needle(&mut self, rotation: Rotation) {
        let dial = &self.assets.dial;
        let rows = self.pixels.as_mut().chunks_exact_mut(dial.width());
        for (y, (row, dial_row)) in rows
            .zip(dial.pixels().chunks_exact(dial.width()))
            .enumerate()
        {
            let columns = self.assets.needle.columns(rotation, y, dial.width());
            if let (Some(to), Some(from)) = (row.get_mut(columns.clone()), dial_row.get(columns)) {
                to.copy_from_slice(from);
            }
        }
    }

    fn draw_needle(&mut self, rotation: Rotation) {
        let side = self.assets.dial.width();
        let needle = &self.assets.needle;
        for (y, row) in self.pixels.as_mut().chunks_exact_mut(side).enumerate() {
            let columns = needle.columns(rotation, y, side);
            let mut position = Position::new(rotation, columns.start, y, side, needle.pivot());
            for pixel in row.get_mut(columns).into_iter().flatten() {
                *pixel = needle.blend(position, *pixel);
                position.advance();
            }
        }
    }
}

impl Needle {
    fn columns(&self, rotation: Rotation, y: usize, side: usize) -> Range<usize> {
        let size = (self.image().width(), self.image().height());
        rotation.columns(y, side, size, self.pivot())
    }

    /// `background` with the needle over it. The needle's pixel is weighed
    /// from the four around `position`, which gives smooth edges at every
    /// angle.
    fn blend(&self, position: Position, background: Rgb565) -> Rgb565 {
        let mut alpha = 0;
        let mut color = Channels::default();
        for (x, y, weight) in position.neighbours() {
            if let Some((pixel, pixel_alpha)) = self.pixel(x, y) {
                alpha += u32::from(pixel_alpha) * weight;
                color += Channels::from(pixel) * weight;
            }
        }
        if alpha == 0 {
            return background;
        }

        let through = Position::ONE.saturating_sub(alpha / 255);
        Rgb565::from((color + Channels::from(background) * through) / Position::ONE)
    }

    /// The colour and the alpha of a pixel, or `None` where the needle is
    /// transparent or outside its image.
    fn pixel(&self, x: i32, y: i32) -> Option<(Rgb565, u8)> {
        let width = self.image().width();
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x >= width {
            return None;
        }
        let index = y * width + x;
        let alpha = *self.alpha().get(index)?;
        if alpha == 0 {
            return None;
        }
        Some((*self.image().pixels().get(index)?, alpha))
    }
}

/// A position in the needle's image, in 1/65536 of a pixel. Whole numbers
/// are the centres of the pixels.
#[derive(Debug, Clone, Copy)]
struct Position {
    x: i32,
    y: i32,
    step: (i32, i32),
}

impl Position {
    const ONE: u32 = 1 << 16;

    fn new(rotation: Rotation, x: usize, y: usize, side: usize, pivot: (i32, i32)) -> Self {
        let fixed = |value: f32| libm::roundf(value * Self::ONE as f32) as i32;
        let (from_x, from_y) = rotation.source(x, y, side, pivot);
        let step = rotation.step();
        Self {
            x: fixed(from_x - 0.5),
            y: fixed(from_y - 0.5),
            step: (fixed(step.0), fixed(step.1)),
        }
    }

    /// Moves one pixel to the right on the screen.
    fn advance(&mut self) {
        self.x = self.x.wrapping_add(self.step.0);
        self.y = self.y.wrapping_add(self.step.1);
    }

    /// The four pixels around the position, with weights that add up to
    /// [`Position::ONE`].
    fn neighbours(self) -> [(i32, i32, u32); 4] {
        let (x, y) = (self.x >> 16, self.y >> 16);
        // The top 8 bits of the fraction.
        let (right, below) = ((self.x >> 8 & 0xff) as u32, (self.y >> 8 & 0xff) as u32);
        let (left, above) = (256 - right, 256 - below);
        [
            (x, y, left * above),
            (x + 1, y, right * above),
            (x, y + 1, left * below),
            (x + 1, y + 1, right * below),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{ROUND_480, ROUND_720};
    use can2::Direction;
    use display_control::{Charging, Driving};

    const BLANK: View = View::Blank { odometer: None };
    const SCREENS: [&Assets; 2] = [&ROUND_480, &ROUND_720];

    fn driving(metres_per_hour: u32) -> View {
        View::Driving(Driving {
            speed: NeedleSpeed::from_metres_per_hour(metres_per_hour),
            state_of_charge: None,
            direction: Direction::Drive,
            ready: true,
            odometer: None,
        })
    }

    fn picture(assets: &'static Assets) -> Picture<Vec<Rgb565>> {
        Picture::new(vec![Rgb565::BLACK; assets.dial.pixels().len()], assets).unwrap()
    }

    fn drawn(assets: &'static Assets, view: &View) -> Picture<Vec<Rgb565>> {
        let mut picture = picture(assets);
        picture.draw(view);
        picture
    }

    #[test]
    fn a_buffer_of_another_size_is_refused() {
        let pixels = vec![Rgb565::BLACK; 480 * 480];

        assert!(Picture::new(pixels.clone(), &ROUND_480).is_some());
        assert!(Picture::new(pixels, &ROUND_720).is_none());
    }

    #[test]
    fn two_buffers_in_turn_show_the_same_as_a_new_picture() {
        for assets in SCREENS {
            let mut buffers = [picture(assets), picture(assets)];
            // Up in uneven steps, with a blank view now and then, and down.
            let up = (0..150_000).step_by(3_700);
            let views = up.clone().chain(up.rev()).enumerate();
            for (frame, speed) in views {
                let view = if frame % 9 == 4 {
                    BLANK
                } else {
                    driving(speed)
                };
                let buffer = &mut buffers[frame % 2];
                buffer.draw(&view);

                assert!(
                    buffer.pixels() == drawn(assets, &view).pixels(),
                    "frame {frame}, {view:?}"
                );
            }
        }
    }

    #[test]
    fn a_view_without_a_speed_has_no_needle() {
        let charging = View::Charging(Charging {
            state_of_charge: None,
            power: None,
        });
        for assets in SCREENS {
            for view in [View::Off, BLANK, charging] {
                let mut picture = drawn(assets, &driving(0));
                assert!(picture.pixels() != assets.dial.pixels());

                picture.draw(&view);
                assert!(picture.pixels() == assets.dial.pixels());
            }
        }
    }

    /// At half the scale the needle points straight up, so each pixel of
    /// its image lands on one pixel of the screen.
    #[test]
    fn a_needle_that_points_up_is_its_image() {
        for assets in SCREENS {
            let side = assets.dial.width();
            let picture = drawn(assets, &driving(70_000));
            let needle = &assets.needle;
            let width = needle.image().width();
            let left = side / 2 - needle.pivot().0 as usize;
            let top = side / 2 - needle.pivot().1 as usize;
            let mut opaque = 0;
            for (index, pixel) in picture.pixels().iter().enumerate() {
                let (x, y) = (index % side, index / side);
                let source = (x.wrapping_sub(left), y.wrapping_sub(top));
                let source = (source.0 < width && source.1 < needle.image().height())
                    .then(|| source.1 * width + source.0);
                match source.map(|source| (needle.alpha()[source], source)) {
                    Some((255, source)) => {
                        assert_eq!(*pixel, needle.image().pixels()[source]);
                        opaque += 1;
                    }
                    None | Some((0, _)) => assert_eq!(*pixel, assets.dial.pixels()[index]),
                    Some(_) => {}
                }
            }
            assert!(opaque > side);
        }
    }

    /// The needle covers the point at 60 % of the radius at the angle of
    /// the scale, and not the points 4 degrees to either side of it.
    #[test]
    fn the_needle_points_at_the_speed() {
        for assets in SCREENS {
            let side = assets.dial.width();
            for speed in (0..=140).step_by(10) {
                let picture = drawn(assets, &driving(speed * 1_000));
                let is_needle = |degrees: f32| {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let radius = side as f32 * 0.3;
                    let centre = side as f32 / 2.0;
                    let x = (centre + radius * sin) as usize;
                    let y = (centre - radius * cos) as usize;
                    picture.pixels()[y * side + x] != assets.dial.pixels()[y * side + x]
                };
                let degrees = -120.0 + 240.0 * speed as f32 / 140.0;

                assert!(is_needle(degrees), "{speed} km/h");
                assert!(!is_needle(degrees - 4.0), "{speed} km/h");
                assert!(!is_needle(degrees + 4.0), "{speed} km/h");
            }
        }
    }

    #[test]
    fn the_needle_stops_at_the_end_of_the_scale() {
        for assets in SCREENS {
            let end = drawn(assets, &driving(140_000));
            for speed in [140_001, 200_000, u32::MAX] {
                assert!(drawn(assets, &driving(speed)).pixels() == end.pixels());
            }
        }
    }

    /// The parts outside `columns` are never drawn, so nothing visible may
    /// be there.
    #[test]
    fn the_columns_hold_every_visible_pixel() {
        for assets in SCREENS {
            let (side, needle) = (assets.dial.width(), &assets.needle);
            for speed in (0..=140_000).step_by(23_330) {
                let rotation = Rotation::from(NeedleSpeed::from_metres_per_hour(speed));
                for y in 0..side {
                    let columns = needle.columns(rotation, y, side);
                    for x in (0..side).filter(|x| !columns.contains(x)) {
                        let position = Position::new(rotation, x, y, side, needle.pivot());
                        let seen = needle.blend(position, Rgb565::BLACK) != Rgb565::BLACK;
                        assert!(!seen, "{speed} m/h at {x}, {y}");
                    }
                }
            }
        }
    }
}
