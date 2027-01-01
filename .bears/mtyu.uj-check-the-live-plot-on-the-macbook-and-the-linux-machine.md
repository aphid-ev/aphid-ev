---
id: mtyu.uj
title: Check the live plot on the MacBook and the Linux machine
status: open
priority: P1
created: "2027-01-01T16:41:30.703938034Z"
updated: "2027-01-01T16:41:30.703938034Z"
tags:
  - manager
  - manual
depends_on:
  - mtyu.j8
---

## Summary
Look at the live plot on both computers before the pages are built on GPUI.

## Steps
1. Start the example with its recipe from `mtyu.j8` on the Linux machine, and let it run for a few minutes.
2. Resize the window, and switch between the light and the dark theme.
3. Do the same on the MacBook, on battery.

## Expected result
- The traces scroll without visible jerks on both.
- The processor load stays low enough that the fan of the laptop does not start.
- Text is sharp on both screens.
- If not, decide on the toolkit again before `mtyu.d6` starts.
