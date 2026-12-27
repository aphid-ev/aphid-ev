# display-ui

Draws the driver display. The graphics are the SVG files in `assets/`, which
`build.rs` rasterizes to RGB565 bitmaps for each screen size.

## Drawing the assets

- The canvas is square. Its size does not matter, because it is scaled to the
  screen, and `dial.svg` and `needle.svg` are scaled alike.
- `dial.svg` is the background. What it leaves transparent becomes black.
- `needle.svg` points straight up and turns around the centre of the canvas.
  Its background is transparent.
- Convert text to paths before saving, in Inkscape with Path > Object to Path.
  The build stops at a file with text or an embedded image in it.
