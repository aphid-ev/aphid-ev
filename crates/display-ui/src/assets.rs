//! The bitmaps that `build.rs` makes from the SVG files.

use crate::Rgb565;

/// The bitmaps for one screen size.
#[derive(Debug)]
pub struct Assets {
    /// The background, which covers the whole screen.
    pub dial: Image,
    pub needle: Needle,
}

/// A rectangle of pixels, row by row from the top left corner.
#[derive(Debug)]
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

/// The needle, pointing straight up and cropped to its visible pixels.
#[derive(Debug)]
pub struct Needle {
    image: Image,
    alpha: &'static [u8],
    pivot: (i32, i32),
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
}

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [(&Assets, usize); 2] = [(&ROUND_480, 480), (&ROUND_720, 720)];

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
        for (assets, side) in SCREENS {
            let (width, height) = (
                assets.needle.image().width(),
                assets.needle.image().height(),
            );
            let rows = || assets.needle.alpha().chunks_exact(width);
            let column = |x: usize| rows().map(move |row| row[x]);

            assert_eq!(assets.needle.alpha().len(), width * height);
            assert!(width < side / 2 && height < side);
            assert!(rows().next().unwrap().iter().any(|&a| a > 0));
            assert!(rows().next_back().unwrap().iter().any(|&a| a > 0));
            assert!(column(0).any(|a| a > 0));
            assert!(column(width - 1).any(|a| a > 0));
        }
    }

    #[test]
    fn the_needle_covers_its_pivot_and_points_up() {
        for (assets, _) in SCREENS {
            let width = assets.needle.image().width();
            let (x, y) = assets.needle.pivot();
            let (x, y) = (usize::try_from(x).unwrap(), usize::try_from(y).unwrap());

            assert_eq!(assets.needle.alpha()[y * width + x], 255);
            assert!(y > assets.needle.image().height() / 2);
        }
    }

    #[test]
    fn the_needle_is_multiplied_by_alpha() {
        for (assets, _) in SCREENS {
            let pixels = assets.needle.image().pixels().iter();
            for (pixel, &alpha) in pixels.zip(assets.needle.alpha()) {
                let limit = (u16::from(alpha) * 63 + 127) / 255;
                assert!(pixel.to_bits() >> 5 & 0x3f <= limit);
            }
        }
    }
}
