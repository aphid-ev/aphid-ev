---
id: mtyu.uj
title: Check the live plot on the MacBook and the Linux machine
status: done
priority: P1
created: "2027-01-01T16:41:30.703938034Z"
updated: "2027-01-02T09:48:09.013537425Z"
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
2. Resize the window.
3. Do the same on the MacBook, on battery.

## Expected result
- The traces scroll without visible jerks on both.
- The processor load stays low enough that the fan of the laptop does not start.
- Text is sharp on both screens.
- If not, decide on the toolkit again before `mtyu.d6` starts.

## Result
- MacBook on battery, by the user on 2027-01-02: it looks and feels smooth, and resizing works well. 60 Hz screen: 76 frames/s, 1.05 ms per frame, 99 % below 2.01 ms, longest 2.12 ms, 0 late.
- Linux machine, measured in `mtyu.j8`: 120 frames/s on a 120 Hz screen, about 0.7 ms per frame, 0 late.

GPUI stays.
