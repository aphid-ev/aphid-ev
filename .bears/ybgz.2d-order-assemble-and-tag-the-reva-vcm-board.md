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
1. `just vcm ci-hardware` (ERC and DRC) on the commit you send to fabrication.
2. Generate the fabrication outputs from that commit and order the board, with the ModICE ME-MX enclosure, header and the MX-150 housings and terminals. Outputs are not committed.
3. Tag that exact commit `vcm-hw-revA`.
4. Assemble one or more boards. Power one from a current-limited bench supply and check every rail before connecting a probe.
5. Check that the high-side outputs are off with both MCUs unprogrammed.

## Safety
Nothing is connected to a contactor, a pack or the car in this task.

## Expected result
A powered revA board with its rails in tolerance, and the STM32G491 and the STM32G431 each reachable over SWD on their STDC14 connectors.