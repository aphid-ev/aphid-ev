//! A frame buffer and the drawing into it.

use crate::assets::{Area, Assets, Font, Lamp, Needle};
use crate::color::{Channels, Rgb565};
use crate::rotation::Rotation;
use aphid_can::{Direction, StateOfCharge};
use display_control::{Distance, NeedleSpeed, View};

/// A frame buffer that holds a drawn view.
///
/// With two buffers in turn, the one to draw in is two frames old. Each
/// `Picture` therefore remembers the values that it shows, and replaces only
/// those.
#[derive(Debug)]
pub struct Picture<P> {
    pixels: P,
    assets: &'static Assets,
    values: Values,
}

/// What is drawn on the dial. A value that is not known is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Values {
    speed: Option<NeedleSpeed>,
    battery: Option<StateOfCharge>,
    odometer: Option<[char; 5]>,
    /// `None` lights no letter.
    gear: Option<Direction>,
    turn_signal: bool,
}

impl From<&View> for Values {
    fn from(view: &View) -> Self {
        match view {
            View::Driving(driving) => Self {
                speed: Some(driving.speed),
                battery: driving.state_of_charge,
                odometer: driving.odometer.map(Self::odometer),
                gear: Some(driving.direction),
                turn_signal: driving.turn_signal,
            },
            View::Blank {
                odometer,
                turn_signal,
            } => Self {
                odometer: odometer.map(Self::odometer),
                turn_signal: *turn_signal,
                ..Self::default()
            },
            View::Charging(charging) => Self {
                battery: charging.state_of_charge,
                turn_signal: charging.turn_signal,
                ..Self::default()
            },
            View::Off => Self::default(),
        }
    }
}

impl Values {
    /// The last five digits of the kilometres. Like the original odometer
    /// it goes on from 0 after 99,999 km.
    fn odometer(reading: Distance) -> [char; 5] {
        [10_000, 1_000, 100, 10, 1].map(|place| {
            let digit = reading.as_kilometres() / place % 10;
            char::from_digit(digit, 10).unwrap_or(' ')
        })
    }
}

impl<P: AsRef<[Rgb565]> + AsMut<[Rgb565]>> Picture<P> {
    /// The letters of the gears, from the left.
    const GEARS: [(char, Direction); 3] = [
        ('D', Direction::Drive),
        ('N', Direction::Neutral),
        ('R', Direction::Reverse),
    ];
    /// How opaque the letter of the selected gear is.
    const LIT: u8 = 255;
    /// How opaque the letters of the other gears are.
    const MUTED: u8 = 50;

    /// Draws a dial without any values into `pixels`. `None` if they are not
    /// exactly one screen of `assets`.
    pub fn new(mut pixels: P, assets: &'static Assets) -> Option<Self> {
        let dial = assets.dial.pixels();
        if pixels.as_ref().len() != dial.len() {
            return None;
        }
        pixels.as_mut().copy_from_slice(dial);

        let mut picture = Self {
            pixels,
            assets,
            values: Values::default(),
        };
        picture.draw_gear(None);
        Some(picture)
    }

    /// The pixels, row by row from the top left corner.
    pub fn pixels(&self) -> &[Rgb565] {
        self.pixels.as_ref()
    }

    /// What the pixels are stored in.
    pub const fn buffer(&self) -> &P {
        &self.pixels
    }

    /// Changes the picture to `view`. A speed or a charge that is not known
    /// has no needle, so that it cannot be taken for zero. For
    /// [`View::Off`] the backlight has to be turned off: the dial stays in
    /// the pixels.
    pub fn draw(&mut self, view: &View) {
        let values = Values::from(view);
        if values == self.values {
            return;
        }
        let Assets {
            speed,
            battery,
            turn_signal,
            ..
        } = self.assets;
        // The needles can cover the other values, so those are always drawn
        // again between the old needles and the new ones.
        if let Some(old) = self.values.speed {
            self.erase_needle(speed, old.into());
        }
        if let Some(old) = self.values.battery {
            self.erase_needle(battery, old.into());
        }
        self.draw_odometer(values.odometer);
        self.draw_gear(values.gear);
        self.draw_lamp(turn_signal, values.turn_signal);
        if let Some(new) = values.battery {
            self.draw_needle(battery, new.into());
        }
        if let Some(new) = values.speed {
            self.draw_needle(speed, new.into());
        }
        self.values = values;
    }

    fn draw_odometer(&mut self, digits: Option<[char; 5]>) {
        let Assets {
            fonts, odometer, ..
        } = self.assets;
        self.erase(odometer.area);
        for (digit, area) in digits.into_iter().flatten().zip(odometer.area.split::<5>()) {
            self.write(digit, &fonts.odometer, area, odometer.color, Self::LIT);
        }
    }

    fn draw_gear(&mut self, selected: Option<Direction>) {
        let Assets { fonts, gear, .. } = self.assets;
        self.erase(gear.area);
        for ((letter, direction), area) in Self::GEARS.into_iter().zip(gear.area.split::<3>()) {
            let opacity = if selected == Some(direction) {
                Self::LIT
            } else {
                Self::MUTED
            };
            self.write(letter, &fonts.gear, area, gear.color, opacity);
        }
    }

    fn draw_lamp(&mut self, lamp: &Lamp, on: bool) {
        let area = lamp.area();
        if !on {
            self.erase(area);
            return;
        }
        let rows = self
            .pixels
            .as_mut()
            .chunks_exact_mut(self.assets.dial.width());
        let lit = lamp.lit().pixels().chunks_exact(area.width.max(1));
        for (row, lit_row) in rows.skip(area.top).zip(lit) {
            if let Some(to) = row.get_mut(area.left..area.left + area.width) {
                to.copy_from_slice(lit_row);
            }
        }
    }

    /// Puts the dial back in `area`.
    fn erase(&mut self, area: Area) {
        let dial = &self.assets.dial;
        let rows = self.pixels.as_mut().chunks_exact_mut(dial.width());
        let rows = rows.zip(dial.pixels().chunks_exact(dial.width()));
        let columns = area.left..area.left + area.width;
        for (row, dial_row) in rows.skip(area.top).take(area.height) {
            if let (Some(to), Some(from)) =
                (row.get_mut(columns.clone()), dial_row.get(columns.clone()))
            {
                to.copy_from_slice(from);
            }
        }
    }

    /// Draws a character in the middle of `area`. What does not fit is left
    /// out, because [`Picture::erase`] would not remove it.
    fn write(&mut self, character: char, font: &Font, area: Area, color: Rgb565, opacity: u8) {
        let Some(glyph) = font.glyph(character) else {
            return;
        };
        let side = self.assets.dial.width();
        let (left, top) = glyph.offset();
        let left = left + (area.width as i32 - glyph.advance()) / 2;
        let top = top + (area.height as i32 + font.cap_height()) / 2;

        for (y, row) in (top..).zip(glyph.alpha().chunks_exact(glyph.width().max(1))) {
            for (x, &alpha) in (left..).zip(row) {
                let (Some(x), Some(y)) = (
                    area.left.checked_add_signed(x as isize),
                    area.top.checked_add_signed(y as isize),
                ) else {
                    continue;
                };
                if !area.contains(x, y) {
                    continue;
                }
                if let Some(pixel) = self.pixels.as_mut().get_mut(y * side + x) {
                    let alpha = u16::from(alpha) * u16::from(opacity) / 255;
                    *pixel = color.over(*pixel, alpha as u8);
                }
            }
        }
    }

    /// Puts the dial back where the needle was.
    fn erase_needle(&mut self, needle: &Needle, rotation: Rotation) {
        let dial = &self.assets.dial;
        let rows = self.pixels.as_mut().chunks_exact_mut(dial.width());
        for (y, (row, dial_row)) in rows
            .zip(dial.pixels().chunks_exact(dial.width()))
            .enumerate()
        {
            let columns = rotation.columns(y, dial.width(), needle);
            if let (Some(to), Some(from)) = (row.get_mut(columns.clone()), dial_row.get(columns)) {
                to.copy_from_slice(from);
            }
        }
    }

    fn draw_needle(&mut self, needle: &Needle, rotation: Rotation) {
        let side = self.assets.dial.width();
        for (y, row) in self.pixels.as_mut().chunks_exact_mut(side).enumerate() {
            let columns = rotation.columns(y, side, needle);
            let mut position = Position::new(rotation, columns.start, y, needle);
            for pixel in row.get_mut(columns).into_iter().flatten() {
                *pixel = needle.blend(position, *pixel);
                position.advance();
            }
        }
    }
}

impl Needle {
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

    fn new(rotation: Rotation, x: usize, y: usize, needle: &Needle) -> Self {
        let fixed = |value: f32| libm::roundf(value * Self::ONE as f32) as i32;
        let (from_x, from_y) = rotation.source(x, y, needle);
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
    use crate::assets::{Field, ROUND_480, ROUND_720};
    use display_control::{Charging, Driving};

    const BLANK: View = View::Blank {
        odometer: None,
        turn_signal: false,
    };
    const SCREENS: [&Assets; 2] = [&ROUND_480, &ROUND_720];

    /// The values are where the needle passes, unlike in the drawings.
    static UNDER_THE_NEEDLE: Assets = Assets {
        odometer: Field {
            area: Area {
                left: 100,
                top: 120,
                width: 280,
                height: 34,
            },
            ..ROUND_480.odometer
        },
        gear: Field {
            area: Area {
                left: 90,
                top: 200,
                width: 88,
                height: 44,
            },
            ..ROUND_480.gear
        },
        ..ROUND_480
    };

    fn driving(metres_per_hour: u32) -> View {
        with_values(metres_per_hour, None, Direction::Drive)
    }

    fn with_values(metres_per_hour: u32, km: Option<u32>, direction: Direction) -> View {
        View::Driving(Driving {
            speed: NeedleSpeed::from_metres_per_hour(metres_per_hour),
            state_of_charge: None,
            direction,
            ready: true,
            odometer: km.map(|km| Distance::from_metres(km * 1_000)),
            turn_signal: false,
        })
    }

    fn turning(metres_per_hour: u32) -> View {
        View::Driving(Driving {
            speed: NeedleSpeed::from_metres_per_hour(metres_per_hour),
            state_of_charge: None,
            direction: Direction::Drive,
            ready: true,
            odometer: None,
            turn_signal: true,
        })
    }

    fn charged(metres_per_hour: u32, state_of_charge: Option<StateOfCharge>) -> View {
        View::Driving(Driving {
            speed: NeedleSpeed::from_metres_per_hour(metres_per_hour),
            state_of_charge,
            direction: Direction::Drive,
            ready: true,
            odometer: None,
            turn_signal: false,
        })
    }

    fn odometer(metres: u32) -> View {
        View::Blank {
            odometer: Some(Distance::from_metres(metres)),
            turn_signal: false,
        }
    }

    /// The pixels in an area, row by row.
    fn inside(picture: &Picture<Vec<Rgb565>>, area: Area) -> Vec<Rgb565> {
        let side = picture.assets.dial.width();
        (area.top..area.top + area.height)
            .flat_map(|y| (area.left..area.left + area.width).map(move |x| y * side + x))
            .map(|index| picture.pixels()[index])
            .collect()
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
        for assets in [&ROUND_480, &ROUND_720, &UNDER_THE_NEEDLE] {
            let mut buffers = [picture(assets), picture(assets)];
            // Up in uneven steps, with a blank view now and then, and down.
            let up = (0..150_000).step_by(3_700);
            let views = up.clone().chain(up.rev()).enumerate();
            for (frame, speed) in views {
                let charge = StateOfCharge::from_half_percent((frame * 7 % 201) as u8);
                let view = match frame % 11 {
                    4 => BLANK,
                    5 => odometer(speed),
                    6 => with_values(speed, None, Direction::Neutral),
                    7 | 8 => charged(speed, charge),
                    9 => turning(speed),
                    _ => with_values(speed, Some(speed), Direction::Drive),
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
            turn_signal: false,
        });
        for assets in SCREENS {
            for view in [View::Off, BLANK, charging] {
                let empty = self::picture(assets);
                let mut picture = drawn(assets, &driving(0));
                assert!(picture.pixels() != empty.pixels());

                picture.draw(&view);
                assert!(picture.pixels() == empty.pixels());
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
            let needle = &assets.speed;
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
                    _ if assets.gear.area.contains(x, y) => {}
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
    fn the_odometer_shows_the_last_five_digits_of_the_kilometres() {
        for assets in SCREENS {
            let picture = drawn(assets, &odometer(12_345_999));

            assert_eq!(picture.values.odometer, Some(['1', '2', '3', '4', '5']));
            for same in [12_345_000, 912_345_000] {
                assert!(drawn(assets, &odometer(same)).pixels() == picture.pixels());
            }
            let next = drawn(assets, &odometer(12_346_000));
            let changed = assets
                .odometer
                .area
                .split::<5>()
                .map(|area| inside(&next, area) != inside(&picture, area));
            assert_eq!(changed, [false, false, false, false, true]);
        }
    }

    #[test]
    fn a_zero_is_shown_and_an_unknown_reading_is_not() {
        for assets in SCREENS {
            let (zero, empty) = (drawn(assets, &odometer(0)), picture(assets));

            for area in assets.odometer.area.split::<5>() {
                assert!(inside(&zero, area) != inside(&empty, area));
            }
            assert!(drawn(assets, &BLANK).pixels() == empty.pixels());
        }
    }

    #[test]
    fn only_the_letter_of_the_selected_gear_is_lit() {
        for assets in SCREENS {
            let letters = assets.gear.area.split::<3>();
            let darkest = |picture: &Picture<Vec<Rgb565>>| {
                letters.map(|area| {
                    let greens = inside(picture, area).into_iter();
                    greens.map(|pixel| pixel.to_bits() >> 5 & 0x3f).min()
                })
            };
            let muted = darkest(&picture(assets));
            let lit = Some(assets.gear.color.to_bits() >> 5 & 0x3f);
            assert!(muted.iter().all(|&letter| letter > lit));

            let directions = [Direction::Drive, Direction::Neutral, Direction::Reverse];
            for (selected, direction) in directions.into_iter().enumerate() {
                let mut expected = muted;
                expected[selected] = lit;

                let picture = drawn(assets, &with_values(0, None, direction));
                assert_eq!(darkest(&picture), expected, "{direction:?}");
            }
        }
    }

    /// All three can be seen on the dial also when no gear is known.
    #[test]
    fn the_muted_letters_are_always_there() {
        for assets in SCREENS {
            let (side, picture) = (assets.dial.width(), drawn(assets, &BLANK));
            for area in assets.gear.area.split::<3>() {
                let changed = picture.pixels().iter().zip(assets.dial.pixels());
                let changed = changed
                    .enumerate()
                    .filter(|(index, (new, dial))| {
                        area.contains(index % side, index / side) && new != dial
                    })
                    .count();
                assert!(changed > area.width * area.height / 10);
            }
        }
    }

    /// The whole of each character, or it would be cut at the edge.
    #[test]
    fn the_characters_fit_in_their_fields() {
        for assets in SCREENS {
            let Assets {
                fonts,
                odometer,
                gear,
                ..
            } = assets;
            let digits = odometer.area.split::<5>();
            let letters = ['D', 'N', 'R'].into_iter().zip(gear.area.split::<3>());
            let fields = ('0'..='9')
                .flat_map(|digit| digits.map(|area| (digit, &fonts.odometer, area)))
                .chain(letters.map(|(letter, area)| (letter, &fonts.gear, area)));
            for (character, font, area) in fields {
                let mut picture = picture(assets);
                picture.pixels.fill(Rgb565::BLACK);
                picture.write(character, font, area, Rgb565::WHITE, 255);

                let drawn = |pixel: &&Rgb565| **pixel != Rgb565::BLACK;
                let glyph = font.glyph(character).unwrap().alpha();
                let visible = glyph
                    .iter()
                    .filter(|&&alpha| Rgb565::WHITE.over(Rgb565::BLACK, alpha) != Rgb565::BLACK)
                    .count();
                assert_eq!(picture.pixels.iter().filter(drawn).count(), visible);
            }
        }
    }

    /// The battery needle covers the point at 80 % of its length at the
    /// angle of the scale, and not the points 5 degrees to either side.
    #[test]
    fn the_battery_needle_points_at_the_charge() {
        for assets in SCREENS {
            let (side, needle) = (assets.dial.width(), &assets.battery);
            for percent in (0..=100).step_by(5) {
                let charge = StateOfCharge::from_half_percent(percent * 2);
                assert!(charge.is_some());
                let without = drawn(assets, &charged(0, None));
                let picture = drawn(assets, &charged(0, charge));
                let is_needle = |degrees: f32| {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let radius = needle.pivot().1 as f32 * 0.8;
                    let x = (needle.centre().0 as f32 + radius * sin) as usize;
                    let y = (needle.centre().1 as f32 - radius * cos) as usize;
                    picture.pixels()[y * side + x] != without.pixels()[y * side + x]
                };
                let degrees = 230.0 - f32::from(percent);

                assert!(is_needle(degrees), "{percent} %");
                assert!(!is_needle(degrees - 5.0), "{percent} %");
                assert!(!is_needle(degrees + 5.0), "{percent} %");
            }
        }
    }

    #[test]
    fn the_battery_is_shown_while_charging() {
        for assets in SCREENS {
            let charging = |state_of_charge| {
                let power = None;
                View::Charging(Charging {
                    state_of_charge,
                    power,
                    turn_signal: false,
                })
            };
            let empty = drawn(assets, &charging(Some(StateOfCharge::EMPTY)));
            let full = drawn(assets, &charging(Some(StateOfCharge::FULL)));
            let unknown = drawn(assets, &charging(None));

            assert!(empty.pixels() != unknown.pixels());
            assert!(empty.pixels() != full.pixels());
            assert!(unknown.pixels() == picture(assets).pixels());
        }
    }

    #[test]
    fn the_turn_signal_is_lit_in_every_view_and_leaves_nothing_behind() {
        for assets in SCREENS {
            let Assets { turn_signal, .. } = assets;
            let blank = |turn_signal| View::Blank {
                odometer: None,
                turn_signal,
            };
            let charging = |turn_signal| {
                View::Charging(Charging {
                    state_of_charge: None,
                    power: None,
                    turn_signal,
                })
            };
            for (off, on) in [
                (driving(0), turning(0)),
                (blank(false), blank(true)),
                (charging(false), charging(true)),
            ] {
                let mut picture = drawn(assets, &on);
                assert_eq!(
                    inside(&picture, turn_signal.area()),
                    turn_signal.lit().pixels()
                );
                picture.draw(&off);
                assert!(picture.pixels() == drawn(assets, &off).pixels());
            }
        }
    }

    /// At 70 km/h the needle is over the symbol. The arrows on both sides of
    /// it have to be seen.
    #[test]
    fn the_needle_hides_little_of_the_turn_signal() {
        for assets in SCREENS {
            let area = assets.turn_signal.area();
            let lit = inside(&drawn(assets, &turning(70_000)), area);
            let off = inside(&drawn(assets, &driving(70_000)), area);
            let symbol = assets.turn_signal.lit().pixels();
            let dial = inside(&picture(assets), area);
            let count =
                |a: &[Rgb565], b: &[Rgb565]| a.iter().zip(b).filter(|(a, b)| a != b).count();

            assert!(count(&lit, &off) * 5 > count(symbol, &dial) * 4);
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
            let side = assets.dial.width();
            let speeds = (0..=140_000).step_by(23_330);
            let speeds = speeds.map(|speed| NeedleSpeed::from_metres_per_hour(speed).into());
            let charges = (0..=200).step_by(40);
            let charges = charges.filter_map(StateOfCharge::from_half_percent);
            let needles = speeds
                .map(|rotation: Rotation| (&assets.speed, rotation))
                .chain(charges.map(|charge| (&assets.battery, charge.into())));
            for (needle, rotation) in needles {
                for y in 0..side {
                    let columns = rotation.columns(y, side, needle);
                    for x in (0..side).filter(|x| !columns.contains(x)) {
                        let position = Position::new(rotation, x, y, needle);
                        let seen = needle.blend(position, Rgb565::BLACK) != Rgb565::BLACK;
                        assert!(!seen, "{rotation:?} at {x}, {y}");
                    }
                }
            }
        }
    }
}
