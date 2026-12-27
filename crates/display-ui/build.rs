//! Rasterizes the SVG files in `assets/` to RGB565 bitmaps, one set for each
//! screen size, and writes the Rust source that includes them.

use resvg::tiny_skia::{Color, Pixmap, PremultipliedColorU8, Transform};
use resvg::usvg::{self, roxmltree};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// The screens, by the name of their asset set and their side in pixels.
const SCREENS: [(&str, u32); 2] = [("ROUND_480", 480), ("ROUND_720", 720)];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = Output(PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    let dial = Drawing::load("assets/dial.svg");
    let needle = Drawing::load("assets/needle.svg");

    let mut source = String::new();
    for (name, side) in SCREENS {
        let dial = out.image(&format!("dial-{side}"), &dial.rasterize(side, Color::BLACK));
        let needle = needle.rasterize(side, Color::TRANSPARENT);
        let bounds = Bounds::of_visible(&needle)
            .unwrap_or_else(|| panic!("assets/needle.svg: nothing is visible"));
        let (pivot_x, pivot_y) = bounds.relative_to_corner(side / 2, side / 2);
        let needle = bounds.crop(&needle);
        let alpha = out.alpha(&format!("needle-{side}"), &needle);
        let needle = out.image(&format!("needle-{side}"), &needle);

        writeln!(
            source,
            "/// The assets of a round screen of {side} by {side} pixels.\n\
             pub static {name}: Assets = Assets {{\n\
             dial: {dial},\n\
             needle: Needle {{ image: {needle}, alpha: {alpha}, pivot: ({pivot_x}, {pivot_y}) }},\n\
             }};"
        )
        .unwrap();
    }
    out.write("assets.rs", source.as_bytes());
}

/// A parsed SVG file with a square canvas.
struct Drawing(usvg::Tree);

impl Drawing {
    /// Elements that resvg leaves out without an error, because the features
    /// for them are off. `flowRoot` is text from old versions of Inkscape.
    const UNSUPPORTED: [&str; 3] = ["text", "flowRoot", "image"];

    fn load(path: &str) -> Self {
        println!("cargo:rerun-if-changed={path}");
        let svg = fs::read_to_string(path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let xml =
            roxmltree::Document::parse(&svg).unwrap_or_else(|error| panic!("{path}: {error}"));
        for node in xml.descendants() {
            let tag = node.tag_name().name();
            assert!(
                !Self::UNSUPPORTED.contains(&tag),
                "{path}:{}: <{tag}> is not supported, convert it to paths",
                xml.text_pos_at(node.range().start).row,
            );
        }

        let tree =
            usvg::Tree::from_xmltree(&xml, &usvg::Options::default(), &usvg::Resolvers::default())
                .unwrap_or_else(|error| panic!("{path}: {error}"));
        let size = tree.size();
        assert!(
            size.width() == size.height(),
            "{path}: the canvas is {} by {} and has to be square",
            size.width(),
            size.height()
        );
        Self(tree)
    }

    /// The drawing at `side` by `side` pixels, on top of `background`.
    fn rasterize(&self, side: u32, background: Color) -> Pixmap {
        let mut pixmap = Pixmap::new(side, side).unwrap();
        pixmap.fill(background);
        let scale = side as f32 / self.0.size().width();
        resvg::render(
            &self.0,
            Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        pixmap
    }
}

/// The pixels from `left` and `top` up to, but not including, `right` and
/// `bottom`.
struct Bounds {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Bounds {
    /// The smallest bounds that hold every pixel that is not transparent.
    fn of_visible(pixmap: &Pixmap) -> Option<Self> {
        let width = pixmap.width();
        (0..)
            .zip(pixmap.pixels())
            .filter(|(_, pixel)| pixel.alpha() > 0)
            .map(|(index, _)| (index % width, index / width))
            .fold(None, |bounds, (x, y)| {
                let Self {
                    left,
                    top,
                    right,
                    bottom,
                } = bounds.unwrap_or(Self {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                });
                Some(Self {
                    left: left.min(x),
                    top: top.min(y),
                    right: right.max(x + 1),
                    bottom: bottom.max(y + 1),
                })
            })
    }

    /// A position on the canvas, counted from the top left corner of these
    /// bounds.
    fn relative_to_corner(&self, x: u32, y: u32) -> (i64, i64) {
        (
            i64::from(x) - i64::from(self.left),
            i64::from(y) - i64::from(self.top),
        )
    }

    fn crop(&self, pixmap: &Pixmap) -> Pixmap {
        let mut cropped = Pixmap::new(self.right - self.left, self.bottom - self.top).unwrap();
        let rows = pixmap.pixels().chunks_exact(pixmap.width() as usize);
        let target = cropped
            .pixels_mut()
            .chunks_exact_mut((self.right - self.left) as usize);
        for (to, from) in target.zip(rows.skip(self.top as usize)) {
            to.copy_from_slice(&from[self.left as usize..self.right as usize]);
        }
        cropped
    }
}

/// The directory of the generated files. The methods that write a bitmap
/// return the Rust expression that includes it.
struct Output(PathBuf);

impl Output {
    fn write(&self, name: impl AsRef<Path>, content: &[u8]) {
        fs::write(self.0.join(name), content).unwrap();
    }

    /// The colours as RGB565, multiplied by alpha.
    fn image(&self, name: &str, pixmap: &Pixmap) -> String {
        let bytes: Vec<u8> = pixmap.pixels().iter().flat_map(Self::rgb565).collect();
        self.write(format!("{name}.rgb565"), &bytes);
        format!(
            "Image {{ width: {}, pixels: {{ \
             static PIXELS: [Rgb565; {}] = bytemuck::must_cast(*include_bytes!(\"{name}.rgb565\")); \
             &PIXELS }} }}",
            pixmap.width(),
            pixmap.pixels().len()
        )
    }

    fn alpha(&self, name: &str, pixmap: &Pixmap) -> String {
        let bytes: Vec<u8> = pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect();
        self.write(format!("{name}.a8"), &bytes);
        format!("include_bytes!(\"{name}.a8\")")
    }

    /// The nearest RGB565 colour, little-endian like the MCU and the PC.
    fn rgb565(pixel: &PremultipliedColorU8) -> [u8; 2] {
        let scale = |value: u8, max: u16| (u16::from(value) * max + 127) / 255;
        let (red, green, blue) = (
            scale(pixel.red(), 31),
            scale(pixel.green(), 63),
            scale(pixel.blue(), 31),
        );
        (red << 11 | green << 5 | blue).to_le_bytes()
    }
}
