---
id: u7ek.ap
title: Decide whether to make or buy the cell module board
status: open
priority: P1
created: "2026-12-22T17:51:42.334808221Z"
updated: "2026-12-22T21:00:45.969382627Z"
tags:
  - bms
  - site
  - safety
---

## Summary
Compare the ST AEK-POW-BMSCC with an own board around the L9963, so that the user can choose. Work through it with the user. The user makes the decision.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.
Also the tasks under this epic.

## Acceptance criteria
What both answers need:
- [ ] A table of which of the 14 inputs take the eight cells and which are shorted or left out. Cells 1, 2, 13 and 14 are used.
- [ ] The wiring of the isoSPI pairs between six boards and the master. The FAULT line and VBAT_UP are used or left out, with the reason.
- [ ] The two NTCs of the module: their resistance curve if it is known, and the divider they need.
- [ ] Fusing of the cell taps, and creepage to the next board in the chain.

Buy:
- [ ] What the ST board's divider gives with the module's NTCs.
- [ ] The drain on a parked car's cells, with the LEDs and the divider counted, and the balancing current and heat.
- [ ] The connector type and whether it is fit for vibration.
- [ ] ST's terms for using an evaluation board in a vehicle.
- [ ] Price and stock for 12 boards and spares.
- [ ] What stops the board from being used in the car, if anything.

Make:
- [ ] The circuit and main parts, and what it does better than the ST board.
- [ ] The size and mounting on the module.
- [ ] A cost estimate for 12 boards and spares, and the work it takes.

Decision:
- [ ] Whether L9963E and L9963F differ in a way that matters to the choice of part or the driver. A text comparison of the two datasheets on 2026-12-22 showed no obvious difference, but it was not a full review.
- [ ] The user has decided. The decision and its reason are on the `bms` page and in the epic, and the tasks that follow from it are planned.

## Implementation notes
- User manual UM3185 Rev 6, section 1.4. Schematic pack and data brief DB5513 from st.com.
- L9963E datasheet sections 6.10.1 (unused cells), 6.11 (chains) and 6.13 (hot plug).
- The model of the module is `wiring/components/battery/cell_module.wb`.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Not verifiable here
The behaviour on a real module. The bench task of this epic covers it.