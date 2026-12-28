//! The bitmaps that `build.rs` makes from the SVG files and the fonts.

use crate::Rgb565;

/// The bitmaps for one screen size.
#[derive(Debug, Clone, Copy)]
pub struct Assets {
    /// The background, which covers the whole screen.
    pub dial: Image,
    /// The needle of the speedometer.
    pub speed: Needle,
    /// The needle of the battery gauge.
    pub battery: Needle,
    /// The green double arrow for both turn signals.
    pub turn_signal: Lamp,
    pub fonts: Fonts,
    /// The window of the odometer, for all its digits together.
    pub odometer: Field,
    /// The place of the three gear letters together.
    pub gear: Field,
}

/// A place for a value on the dial.
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub area: Area,
    /// The colour of the characters.
    pub color: Rgb565,
}

/// A rectangle on the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

impl Area {
    /// The columns of `N` parts beside each other, from the left.
    pub fn split<const N: usize>(self) -> [Self; N] {
        core::array::from_fn(|index| {
            let edge = |index: usize| index * self.width / N;
            Self {
                left: self.left + edge(index),
                width: edge(index + 1) - edge(index),
                ..self
            }
        })
    }

    pub const fn contains(self, x: usize, y: usize) -> bool {
        x >= self.left && y >= self.top && x < self.left + self.width && y < self.top + self.height
    }
}

/// The fonts for one screen size, each with only the characters it is for.
#[derive(Debug, Clone, Copy)]
pub struct Fonts {
    /// The digits of the odometer.
    pub odometer: Font,
    /// A large and bold R, N and D.
    pub gear: Font,
    /// Letters, digits and space, for short messages.
    pub text: Font,
}

/// A rectangle of pixels, row by row from the top left corner.
#[derive(Debug, Clone, Copy)]
pub struct Image {
    width: usize,
    pixels: &'static [Rgb565],
}

impl Image {
    pub const fn width(&self) -> usize {
        self.width
    }

    pub const fn height(&self) -> usize {
        self.pixels.len() / self.width
    }

    pub const fn pixels(&self) -> &'static [Rgb565] {
        self.pixels
    }
}

/// A needle, pointing straight up and cropped to its visible pixels.
#[derive(Debug, Clone, Copy)]
pub struct Needle {
    image: Image,
    alpha: &'static [u8],
    pivot: (i32, i32),
    centre: (i32, i32),
}

impl Needle {
    /// The colours, already multiplied by alpha. A pixel is drawn as its
    /// colour plus the background times one minus alpha.
    pub const fn image(&self) -> &Image {
        &self.image
    }

    /// How opaque each pixel of the image is, from 0 to 255.
    pub const fn alpha(&self) -> &'static [u8] {
        self.alpha
    }

    /// The point the needle turns around, as x and y from the top left
    /// corner of the image. It is the corner between four pixels and not
    /// the centre of one, because the screen has an even number of pixels.
    pub const fn pivot(&self) -> (i32, i32) {
        self.pivot
    }

    /// Where the pivot is on the screen. It is the corner between four
    /// pixels too.
    pub const fn centre(&self) -> (i32, i32) {
        self.centre
    }
}

/// A lamp in the dial. While it is off the dial shows at its place.
#[derive(Debug, Clone, Copy)]
pub struct Lamp {
    area: Area,
    lit: Image,
}

impl Lamp {
    pub const fn area(&self) -> Area {
        self.area
    }

    /// What the area looks like while the lamp is lit, with the dial around
    /// the symbol.
    pub const fn lit(&self) -> &Image {
        &self.lit
    }
}

/// Characters of one font in one size.
#[derive(Debug, Clone, Copy)]
pub struct Font {
    cap_height: i32,
    glyphs: &'static [Glyph],
}

impl Font {
    /// `None` for a character that the font was built without.
    pub fn glyph(&self, character: char) -> Option<&'static Glyph> {
        self.glyphs
            .iter()
            .find(|glyph| glyph.character == character)
    }

    /// The height of the capitals and the digits, in pixels.
    pub const fn cap_height(&self) -> i32 {
        self.cap_height
    }
}

/// The bitmap of a character, which is drawn in any colour.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    character: char,
    advance: i32,
    offset: (i32, i32),
    width: usize,
    alpha: &'static [u8],
}

impl Glyph {
    /// How far to the right the next character starts, in pixels.
    pub const fn advance(&self) -> i32 {
        self.advance
    }

    /// The top left pixel, as x and y down from where the character starts
    /// on the baseline.
    pub const fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// The pixels in each row. Zero for a space.
    pub const fn width(&self) -> usize {
        self.width
    }

    /// How opaque each pixel is, from 0 to 255, row by row from the top left
    /// corner.
    pub const fn alpha(&self) -> &'static [u8] {
        self.alpha
    }
}

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [(&Assets, usize); 2] = [(&ROUND_480, 480), (&ROUND_720, 720)];

    fn needles() -> impl Iterator<Item = (&'static Needle, usize)> {
        let each =
            |(assets, side): (&'static Assets, _)| [(&assets.speed, side), (&assets.battery, side)];
        SCREENS.into_iter().flat_map(each)
    }

    #[test]
    fn the_dial_covers_the_screen() {
        for (assets, side) in SCREENS {
            assert_eq!(assets.dial.width(), side);
            assert_eq!(assets.dial.height(), side);
            assert!(assets.dial.pixels().iter().any(|&p| p != Rgb565::BLACK));
        }
    }

    #[test]
    fn the_needle_is_cropped_to_its_visible_pixels() {
        for (needle, side) in needles() {
            let (width, height) = (needle.image().width(), needle.image().height());
            let rows = || needle.alpha().chunks_exact(width);
            let column = |x: usize| rows().map(move |row| row[x]);

            assert_eq!(needle.alpha().len(), width * height);
            assert!(width < side / 2 && height < side);
            assert!(rows().next().unwrap().iter().any(|&a| a > 0));
            assert!(rows().next_back().unwrap().iter().any(|&a| a > 0));
            assert!(column(0).any(|a| a > 0));
            assert!(column(width - 1).any(|a| a > 0));
        }
    }

    #[test]
    fn the_needle_covers_its_pivot_and_points_up() {
        for (needle, _) in needles() {
            let width = needle.image().width();
            let (x, y) = needle.pivot();
            let (x, y) = (usize::try_from(x).unwrap(), usize::try_from(y).unwrap());

            assert_eq!(needle.alpha()[y * width + x], 255);
            assert!(y > needle.image().height() / 2);
        }
    }

    #[test]
    fn the_needle_is_multiplied_by_alpha() {
        for (needle, _) in needles() {
            let pixels = needle.image().pixels().iter();
            for (pixel, &alpha) in pixels.zip(needle.alpha()) {
                let limit = (u16::from(alpha) * 63 + 127) / 255;
                assert!(pixel.to_bits() >> 5 & 0x3f <= limit);
            }
        }
    }

    #[test]
    fn the_turn_signal_is_a_green_symbol_that_is_as_wide_on_both_sides() {
        for (assets, side) in SCREENS {
            let (area, lit) = (assets.turn_signal.area(), assets.turn_signal.lit());
            assert_eq!((lit.width(), lit.height()), (area.width, area.height));
            assert_eq!(area.left + area.width / 2, side / 2);

            let greens = lit.pixels().iter().filter(|pixel| {
                let bits = pixel.to_bits();
                // Green has one bit more than the other two.
                (bits >> 6 & 31) > 2 * (bits >> 11) && (bits >> 6 & 31) > 2 * (bits & 31)
            });
            assert!(greens.count() > lit.pixels().len() / 3);
        }
    }

    /// Each value is erased by itself, so it must not remove another one.
    #[test]
    fn the_values_do_not_overlap() {
        for (assets, side) in SCREENS {
            let areas = [
                assets.odometer.area,
                assets.gear.area,
                assets.turn_signal.area(),
            ];
            for index in 0..side * side {
                let (x, y) = (index % side, index / side);
                let covering = areas.iter().filter(|area| area.contains(x, y));
                assert!(covering.count() <= 1, "{x}, {y}");
            }
        }
    }

    #[test]
    fn each_font_has_its_characters() {
        for (Assets { fonts, .. }, _) in SCREENS {
            let mut text = ('a'..='z').chain('A'..='Z').chain('0'..='9');

            assert!(('0'..='9').all(|c| fonts.odometer.glyph(c).is_some()));
            assert!(
                ['R', 'N', 'D']
                    .iter()
                    .all(|&c| fonts.gear.glyph(c).is_some())
            );
            assert!(text.all(|c| fonts.text.glyph(c).is_some()));
            assert!(fonts.text.glyph('%').is_none());
        }
    }

    #[test]
    fn a_space_is_only_an_advance() {
        for (assets, _) in SCREENS {
            let space = assets.fonts.text.glyph(' ').unwrap();

            assert!(space.advance() > 0);
            assert!(space.alpha().is_empty());
        }
    }

    #[test]
    fn a_glyph_is_upright_and_filled() {
        for (assets, _) in SCREENS {
            let glyph = assets.fonts.text.glyph('L').unwrap();
            let rows: Vec<_> = glyph.alpha().chunks_exact(glyph.width()).collect();
            let (middle, right) = (rows.len() / 2, glyph.width() - 2);

            assert!(rows[middle].contains(&255));
            assert_eq!(rows[middle][right], 0);
            assert!(rows[rows.len() - 2][right] > 0);
        }
    }

    #[test]
    fn letters_stand_on_the_baseline() {
        let bottom = |glyph: &Glyph| {
            let rows = glyph.alpha().len() / glyph.width();
            glyph.offset().1 + i32::try_from(rows).unwrap()
        };
        for (Assets { fonts, .. }, _) in SCREENS {
            for character in ['R', 'N', 'D'] {
                assert_eq!(bottom(fonts.gear.glyph(character).unwrap()), 0);
            }
            assert_eq!(bottom(fonts.text.glyph('x').unwrap()), 0);
            assert!(bottom(fonts.text.glyph('p').unwrap()) > 0);
        }
    }

    #[test]
    fn the_gear_is_the_largest_and_the_text_the_smallest() {
        let height = |font: &Font, character| -font.glyph(character).unwrap().offset().1;
        for (Assets { fonts, .. }, _) in SCREENS {
            assert!(height(&fonts.gear, 'D') > height(&fonts.odometer, '1'));
            assert!(height(&fonts.odometer, '1') > height(&fonts.text, '1'));
        }
    }

    #[test]
    fn an_area_is_split_without_gaps() {
        let area = Area {
            left: 3,
            top: 5,
            width: 122,
            height: 7,
        };
        let parts = area.split::<5>();

        let mut left = area.left;
        for part in parts {
            assert_eq!((part.left, part.top, part.height), (left, 5, 7));
            assert!(part.width == 24 || part.width == 25);
            left += part.width;
        }
        assert_eq!(left, area.left + area.width);
    }
}
