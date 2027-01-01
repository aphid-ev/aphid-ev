---
id: mtyu.j8
title: Open a GPUI window for the manager and try a live plot in it
status: done
priority: P1
created: "2027-01-01T16:41:30.685050317Z"
updated: "2027-01-01T23:37:26.342256061Z"
tags:
  - manager
  - ci
depends_on:
  - mtyu.uh
attempts: 1
---

## Summary
The window crate with GPUI and gpui-kit, and a plot that scrolls with live data. The plot is the part of the toolkit that nobody has tried, so it comes before the pages are built.

## Component
`apps/manager`, its `just` recipes, `.github/`.

## Acceptance criteria
- [ ] `apps/manager` is the program `manager`, on `gpui` 0.3 and `gpui-kit` 1. It opens an empty window on Linux and macOS.
- [x] A plot component draws three traces over the last 30 s, with a new point in each every 50 ms. It has a scale with units, and a gap where a value is unknown.
- [x] An example in the crate shows the plot with made-up data and prints the time per frame.
- [x] `just manager run` starts the window, and a recipe starts the example.
- [ ] CI installs the Linux libraries that GPUI needs and runs `just host ci` with a test on GPUI's headless platform.
- [ ] CI builds the window and the command line on macOS when the apps or the crates change.

The window opens on Linux. The open criteria need the first run of CI on the pull request: the build on macOS and the Linux packages. That the window opens on macOS is checked in `mtyu.uj`.

## Implementation notes
- gpui-kit has line charts and a `plot` module. Check whether they can take new data at this rate before drawing the plot on a canvas.
- Look the API up in the sources of the version in `Cargo.lock`. Both crates change quickly.
- The Linux packages are those that the CI of Granit installs: `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev`.
- Windows is not supported for now. Add no code for it.
- If the plot cannot be made smooth, stop and tell the user. The choice of toolkit is then open again.

## Verification
`just host ci`, `actionlint`.

## Not verifiable here
How it looks and feels on a screen, see `mtyu.uj`.
