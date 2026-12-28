//! Rasterizes the SVG files in `assets/` to RGB565 bitmaps and the characters
//! of the fonts to alpha bitmaps, one set for each screen size, and writes the
//! Rust source that includes them.

use resvg::tiny_skia::{
    Color, FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Transform,
};
use resvg::usvg::{self, roxmltree};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};
use ttf_parser::{Face, OutlineBuilder};

/// The screens, by the name of their asset set and their side in pixels.
const SCREENS: [(&str, u32); 2] = [("ROUND_480", 480), ("ROUND_720", 720)];

/// The fonts, by their names in `Fonts`.
const FONTS: [FontSpec; 3] = [
    FontSpec {
        name: "odometer",
        path: "assets/fonts/BarlowCondensed-Medium.ttf",
        size: 54,
        characters: "0123456789",
    },
    FontSpec {
        name: "gear",
        path: "assets/fonts/BarlowCondensed-Bold.ttf",
        size: 80,
        characters: "RND",
    },
    FontSpec {
        name: "text",
        path: "assets/fonts/BarlowCondensed-Medium.ttf",
        size: 40,
        characters: " 0123456789\
                     ABCDEFGHIJKLMNOPQRSTUVWXYZ\
                     abcdefghijklmnopqrstuvwxyz",
    },
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = Output(PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    let dial = Drawing::load("assets/dial.svg");
    let needle = Drawing::load("assets/needle.svg");
    let battery = Drawing::load("assets/battery-needle.svg");
    let turn_signal = Drawing::load("assets/turn-signal.svg");
    let layout = Drawing::load("assets/layout.svg");

    let mut source = String::new();
    for (name, side) in SCREENS {
        let dial = dial.rasterize(side, Color::BLACK);
        let turn_signal = out.lamp("turn-signal", &turn_signal, &dial);
        let dial = out.image(&format!("dial-{side}"), &dial);
        let speed = out.needle("needle", &needle, side, (side / 2, side / 2));
        let battery = out.needle("battery", &battery, side, layout.centre("battery", side));

        let fonts: String = FONTS
            .iter()
            .map(|font| format!("{}: {},\n", font.name, font.rasterize(side, &out)))
            .collect();

        writeln!(
            source,
            "/// The assets of a round screen of {side} by {side} pixels.\n\
             pub static {name}: Assets = Assets {{\n\
             dial: {dial},\n\
             speed: {speed},\n\
             battery: {battery},\n\
             turn_signal: {turn_signal},\n\
             fonts: Fonts {{ {fonts} }},\n\
             odometer: {},\n\
             gear: {},\n\
             }};",
            layout.field("odometer", side),
            layout.field("gear", side),
        )
        .unwrap();
    }
    out.write("assets.rs", source.as_bytes());
}

/// A parsed SVG file with a square canvas.
struct Drawing {
    path: &'static str,
    tree: usvg::Tree,
}

impl Drawing {
    /// Elements that resvg leaves out without an error, because the features
    /// for them are off. `flowRoot` is text from old versions of Inkscape.
    const UNSUPPORTED: [&str; 3] = ["text", "flowRoot", "image"];

    fn load(path: &'static str) -> Self {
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
        Self { path, tree }
    }

    /// The Rust expression for the place and the colour of the rectangle with
    /// this ID, on a screen of `side` pixels.
    fn field(&self, id: &str, side: u32) -> String {
        let path = self.path;
        let rectangle = self.shape(id);
        let Some(usvg::Paint::Color(color)) = rectangle.fill().map(|fill| fill.paint()) else {
            panic!("{path}: {id} has to be filled with one colour");
        };
        let color = PremultipliedColorU8::from_rgba(color.red, color.green, color.blue, 255);
        let color = u16::from_le_bytes(Output::rgb565(&color.unwrap()));

        format!(
            "Field {{ area: {}, color: Rgb565::from_bits({color}) }}",
            self.bounds(id, side).area()
        )
    }

    /// The pixel corner nearest to the centre of the shape with this ID.
    fn centre(&self, id: &str, side: u32) -> (u32, u32) {
        let area = self.bounds(id, side);
        ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
    }

    /// The pixels that the shape with this ID covers on a screen of `side`
    /// pixels.
    fn bounds(&self, id: &str, side: u32) -> Bounds {
        let path = self.path;
        let bounds = self
            .shape(id)
            .abs_bounding_box()
            .unwrap_or_else(|| panic!("{path}: {id} has no size"));
        let pixels = |length: f32| {
            let pixels = (length * self.scale(side)).round();
            assert!(
                (0.0..=side as f32).contains(&pixels),
                "{path}: {id} is outside the canvas"
            );
            pixels as u32
        };
        Bounds {
            left: pixels(bounds.left()),
            top: pixels(bounds.top()),
            right: pixels(bounds.right()),
            bottom: pixels(bounds.bottom()),
        }
    }

    fn shape(&self, id: &str) -> &usvg::Path {
        match self.tree.node_by_id(id) {
            Some(usvg::Node::Path(shape)) => shape,
            _ => panic!("{}: has no visible shape with the ID {id}", self.path),
        }
    }

    /// Pixels per unit of the canvas on a screen of `side` pixels.
    fn scale(&self, side: u32) -> f32 {
        side as f32 / self.tree.size().width()
    }

    /// The drawing at `side` by `side` pixels, on top of `background`.
    fn rasterize(&self, side: u32, background: Color) -> Pixmap {
        let mut pixmap = Pixmap::new(side, side).unwrap();
        pixmap.fill(background);
        self.draw_over(&mut pixmap);
        pixmap
    }

    /// Draws on top of a square `pixmap`, scaled to its size.
    fn draw_over(&self, pixmap: &mut Pixmap) {
        let scale = self.scale(pixmap.width());
        resvg::render(
            &self.tree,
            Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
    }
}

/// Some characters of a font file, in one size.
struct FontSpec {
    name: &'static str,
    path: &'static str,
    /// The size of the font in pixels on a screen of [`Self::CANVAS`].
    size: u32,
    characters: &'static str,
}

impl FontSpec {
    /// The side of the screen that the sizes are given for.
    const CANVAS: u32 = 720;

    /// Writes the bitmap of each character for a screen of `side` pixels, and
    /// returns the Rust expression for the font.
    fn rasterize(&self, side: u32, out: &Output) -> String {
        let Self { name, path, .. } = self;
        println!("cargo:rerun-if-changed={path}");
        let file = fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let face = Face::parse(&file, 0).unwrap_or_else(|error| panic!("{path}: {error}"));
        let pixels = (self.size * side) as f32 / Self::CANVAS as f32;
        let scale = pixels / f32::from(face.units_per_em());

        let glyphs: String = self
            .characters
            .chars()
            .map(|character| {
                let id = face
                    .glyph_index(character)
                    .unwrap_or_else(|| panic!("{path}: has no {character:?}"));
                let advance = f32::from(face.glyph_hor_advance(id).unwrap_or(0)) * scale;
                let mut outline = Outline {
                    path: PathBuilder::new(),
                    scale,
                };
                face.outline_glyph(id, &mut outline);
                let (offset, width, alpha) = match outline.rasterize() {
                    Some((offset, pixmap)) => {
                        let file = format!("{name}-{side}-{:02x}", u32::from(character));
                        (offset, pixmap.width(), out.alpha(&file, &pixmap))
                    }
                    // A space.
                    None => ((0, 0), 0, "&[]".to_owned()),
                };
                format!(
                    "Glyph {{ character: {character:?}, advance: {}, offset: {offset:?}, \
                     width: {width}, alpha: {alpha} }},\n",
                    advance.round()
                )
            })
            .collect();
        let cap_height = f32::from(
            face.capital_height()
                .unwrap_or_else(|| panic!("{path}: has no height of the capitals")),
        ) * scale;
        format!(
            "Font {{ cap_height: {}, glyphs: &[{glyphs}] }}",
            cap_height.round()
        )
    }
}

/// The outline of a character in pixels, with y down from the baseline.
struct Outline {
    path: PathBuilder,
    scale: f32,
}

impl Outline {
    /// The filled outline, and where its top left pixel is from the start of
    /// the baseline. `None` for a character without an outline.
    fn rasterize(self) -> Option<((i32, i32), Pixmap)> {
        let path = self.path.finish()?;
        let bounds = path.bounds();
        let (left, top) = (bounds.left().floor(), bounds.top().floor());
        let width = bounds.right().ceil() - left;
        let height = bounds.bottom().ceil() - top;
        let mut pixmap = Pixmap::new(width as u32, height as u32)?;
        pixmap.fill_path(
            &path,
            &Paint::default(),
            FillRule::Winding,
            Transform::from_translate(-left, -top),
            None,
        );
        Some(((left as i32, top as i32), pixmap))
    }
}

/// A font has y up.
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x * self.scale, -y * self.scale);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x * self.scale, -y * self.scale);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.scale;
        self.path.quad_to(x1 * s, -y1 * s, x * s, -y * s);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.scale;
        self.path
            .cubic_to(x1 * s, -y1 * s, x2 * s, -y2 * s, x * s, -y * s);
    }

    fn close(&mut self) {
        self.path.close();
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

    /// The Rust expression for the area of these bounds.
    fn area(&self) -> String {
        format!(
            "Area {{ left: {}, top: {}, width: {}, height: {} }}",
            self.left,
            self.top,
            self.right - self.left,
            self.bottom - self.top
        )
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

    /// A needle that is drawn pointing straight up from the centre of its
    /// canvas, and turns around `centre` on a screen of `side` pixels.
    fn needle(&self, name: &str, drawing: &Drawing, side: u32, centre: (u32, u32)) -> String {
        let needle = drawing.rasterize(side, Color::TRANSPARENT);
        let bounds = Bounds::of_visible(&needle)
            .unwrap_or_else(|| panic!("{}: nothing is visible", drawing.path));
        let needle = bounds.crop(&needle);
        format!(
            "Needle {{ image: {}, alpha: {}, pivot: {:?}, centre: {centre:?} }}",
            self.image(&format!("{name}-{side}"), &needle),
            self.alpha(&format!("{name}-{side}"), &needle),
            bounds.relative_to_corner(side / 2, side / 2),
        )
    }

    /// A lamp that is drawn lit at its place on the canvas. The bitmap has
    /// the dial behind it, so the MCU copies it without any blending.
    fn lamp(&self, name: &str, drawing: &Drawing, dial: &Pixmap) -> String {
        let side = dial.width();
        let bounds = Bounds::of_visible(&drawing.rasterize(side, Color::TRANSPARENT))
            .unwrap_or_else(|| panic!("{}: nothing is visible", drawing.path));
        let mut lit = dial.clone();
        drawing.draw_over(&mut lit);
        format!(
            "Lamp {{ area: {}, lit: {} }}",
            bounds.area(),
            self.image(&format!("{name}-{side}"), &bounds.crop(&lit)),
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
