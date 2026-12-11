---
id: ybgz.58
title: Lay out the VCM board
status: open
priority: P1
created: "2026-12-11T18:08:00.435955991Z"
updated: "2026-12-11T18:51:44.675137071Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - ybgz.9k
---

## Summary
`ecus/vcm/hardware` has no `.kicad_pcb`: the old layout was dropped when the project was converted to KiCad 10. Lay out the board from the redesigned schematic.

## Steps
- Create `aphid-vehicle-controller.kicad_pcb` for the Cinch ModICE ME-MX enclosure, 581-01-30-075, and the 40-position header, 581-01-40-011.
- Take the outline, the header footprint and the keep-out areas from sheet 2 of Cinch drawing 581 01 40 011: a board of 85.1 mm by 107.75 mm, 1.57 mm thick, with 40 holes of 1.27 mm on a 3.5 mm pitch in two rows 4.0 mm apart.
- 4 layers, to the shared rules in `aphid-vehicle-controller.kicad_dru` (a symlink to `ecus/pcb-4layer.kicad_dru`). Change the shared file, not Board Setup.
- Keep the monitor MCU's regulator, clock and CAN transceiver apart from the main MCU's, so one fault on the board cannot take out both.
- Size the copper from the two B+ pins to the high-side switches, and from the two GND pins, for the 10 A feed.
- Put both STDC14 debug connectors where a probe reaches them with the board in the enclosure base.

## Safety
The contactor high-side supply and the path the monitor uses to cut it are on this board.

## Expected result
`just vcm ci-hardware` passes: ERC clean, DRC with 0 violations, 0 unconnected items and 0 schematic parity issues.