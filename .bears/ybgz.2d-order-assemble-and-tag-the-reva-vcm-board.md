---
id: ybgz.2d
title: Order, assemble and tag the revA VCM board
status: open
priority: P1
created: "2026-12-11T18:08:09.454267617Z"
updated: "2026-12-11T18:08:09.454267617Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - ybgz.58
---

## Summary
Build the first VCM boards from the finished layout, as far as power and both MCUs on a probe. The rest of the bring-up in the M5 epic follows with firmware.

## Steps
1. Check every number in the `JLCPCB` fields against JLCPCB's parts library: that it is the intended part and that it is in stock. The user chose on 2026-12-20 to do this at the order and not before the layout.
2. Mark the parts you mount yourself "Do not populate", such as the ModICE header, and exclude the test points from the BOM and the position files. `just fab vcm` fails until this is done.
3. Follow "Releases" in the README: check the files of `just fab vcm` in JLCPCB's preview, push the tag `vcm-hw-revA`, order from the draft release and publish it. Order the ModICE ME-MX enclosure, header and the MX-150 housings and terminals too.
4. Assemble one or more boards. Power one from a current-limited bench supply and check every rail before connecting a probe.
5. Check that the high-side outputs are off with both MCUs unprogrammed.

## Safety
Nothing is connected to a contactor, a pack or the car in this task.

## Expected result
A powered revA board with its rails in tolerance, and the STM32G491 and the STM32G431 each reachable over SWD on their STDC14 headers, which the user solders on the underside.