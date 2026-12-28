# display-ui

Draws the driver display. The graphics are the SVG files in `assets/`, which
`build.rs` rasterizes to RGB565 bitmaps for each screen size. It also makes
bitmaps of the characters that the display writes, from the font files in
`assets/fonts/`.

## Drawing the assets

- The canvas is square. Its size does not matter, because it is scaled to the
  screen, and all drawings are scaled alike.
- `dial.svg` is the background. What it leaves transparent becomes black.
- The needle's scale is 0 to 140 km/h from -120 to 120 degrees. If `dial.svg`
  gets another one, change `Scale` in `src/rotation.rs` as well.
- `needle.svg` points straight up and turns around the centre of the canvas.
  Its background is transparent.
- `battery-needle.svg` is the needle of the battery gauge. It is drawn in the
  same way, straight up from the centre of the canvas. The circle `battery` in
  `layout.svg` says where it is put.
- The battery scale in `dial.svg` goes from 0 at 230 degrees to full at 130
  degrees, clockwise from straight up, so the needle points down. It is in
  `Scale` too.
- `turn-signal.svg` is the turn signal lamp while it is lit, drawn at its place
  on the dial. While it is off only the dial is shown there, so an unlit lens
  belongs to `dial.svg`. The needle passes over it.
- `layout.svg` is never shown. Its rectangles say where the values are written:
  `odometer` for the five digits together and `gear` for the three letters. The
  characters get the fill colour, and the letters of the gears that are not
  selected are almost transparent. Keep the IDs when
  you move them. The windows behind the digits belong to `dial.svg`.
- Convert text to paths before saving, in Inkscape with Path > Object to Path.
  The build stops at a file with text or an embedded image in it.

## Changing the fonts

`FONTS` in `build.rs` lists the font file, the size and the characters of each
font. The size is in pixels on the 720 by 720 screen and is scaled for the
smaller one. The tests check that the odometer and the gear fit in their
rectangles. A character that is not in the list cannot be written on the
display.

The files are Barlow Condensed from
[Google Fonts](https://github.com/google/fonts/tree/main/ofl/barlowcondensed),
under the SIL Open Font License in `assets/fonts/OFL.txt`. Put the license of
a new font beside it.
