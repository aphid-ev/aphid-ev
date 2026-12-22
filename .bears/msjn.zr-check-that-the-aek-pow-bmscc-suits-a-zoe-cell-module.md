---
id: msjn.zr
title: Check that the AEK-POW-BMSCC suits a Zoe cell module
status: open
priority: P1
created: "2026-12-22T17:51:42.334808221Z"
updated: "2026-12-22T17:51:42.334808221Z"
tags:
  - bms
  - site
  - safety
---

## Summary
Work out from the documents how the AEK-POW-BMSCC connects to an 8s2p Zoe module and to its neighbours, and whether it can stay in the car.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [ ] A table of which of the 14 inputs take the eight cells and which connector pins are shorted. Cells 1, 2, 13 and 14 are used.
- [ ] The wiring of the isoSPI pairs between six boards and the master. The FAULT line and VBAT_UP are used or left out, with the reason.
- [ ] The two NTCs of the module: their resistance curve if it is known, and what the board's divider gives with them.
- [ ] The drain on a parked car's cells, with the LEDs and the divider counted, and the balancing current and heat.
- [ ] The connector type and whether it is fit for vibration. Fusing of the cell taps. Creepage to the next board in the chain.
- [ ] Whether L9963E and L9963F differ in a way that matters to the driver. A text comparison of the two datasheets on 2026-12-22 showed no obvious difference, but it was not a full review.
- [ ] ST's terms for using an evaluation board in a vehicle.
- [ ] What stops the board from being used in the car, if anything. The user decides later whether to design an own board.

## Implementation notes
- User manual UM3185 Rev 6, section 1.4. Schematic pack and data brief DB5513 from st.com.
- L9963E datasheet sections 6.10.1 (unused cells), 6.11 (chains) and 6.13 (hot plug).
- The model of the module is `wiring/components/battery/cell_module.wb`.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Not verifiable here
The behaviour on a real module. The bench task of this epic covers it.
