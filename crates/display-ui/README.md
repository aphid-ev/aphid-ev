# display-ui

Draws the driver display. The graphics are the SVG files in `assets/`, which
`build.rs` rasterizes to RGB565 bitmaps for each screen size.

## Drawing the assets

- The canvas is square. Its size does not matter, because it is scaled to the
  screen, and `dial.svg` and `needle.svg` are scaled alike.
- `dial.svg` is the background. What it leaves transparent becomes black.
- The needle's scale is 0 to 140 km/h from -120 to 120 degrees. If `dial.svg`
  gets another one, change `Scale` in `src/rotation.rs` as well.
- `needle.svg` points straight up and turns around the centre of the canvas.
  Its background is transparent.
- Convert text to paths before saving, in Inkscape with Path > Object to Path.
  The build stops at a file with text or an embedded image in it.
