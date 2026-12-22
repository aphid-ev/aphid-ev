---
id: msjn.uk
title: Set the insulation basis and the barriers of the BMS boards
status: in_progress
priority: P1
created: "2026-12-22T17:51:42.397146035Z"
updated: "2026-12-22T21:35:53.969828457Z"
tags:
  - bms
  - site
  - safety
attempts: 1
---

## Summary
Set the insulation basis for the BMS boards: working voltage, creepage and clearance, and where the barriers run on the master and on the measurement board.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [ ] The standard, pollution degree and material group, and the creepage and clearance they give for 408 V. The user confirms the choice.
- [x] The rating of the ModICE header and the MX-150 plug. Neither has one for pack voltage, so the pack voltage moved to the measurement board.
- [ ] A rough placement of the master: plug B, the isoSPI transformer, the MCU and plug A.
- [ ] A rough placement of the measurement board: the connectors, the fuses, the amplifiers and the barrier.

## Findings on 2026-12-22
- Molex PS-33472-000 F16 section 5.1 describes the MX-150 for up to 14 V and up to 60 V, and refers higher voltages to the customer's safety engineer. Section 5.1.5 gives 63 V at pollution degree 2 between adjacent cavities. The Molex catalogue says 500 V. Revision F20 exists and was not read.
- Cinch gives no voltage rating for the header, on drawing 581 01 40 011 or in the ME-MX datasheet.
- 96 cells at the 4.25 V trip limit are 408 V.
- Proposed basis, not confirmed by the user: IEC 60664-1, pollution degree 2, material group III. Interpolated to 408 V this is 4.1 mm for basic and 8.2 mm for reinforced insulation, with 10 mm across a barrier where there is room. The values come from TI SLUP419 table 3, not from the standard, and the interpolation has to be checked against it.
- The AMC3302-Q1 and AMC3330-Q1 have at least 8 mm creepage across the package. The board under them may need a slot.
- With pins 2 to 4 and 12 to 14 of plug B empty, the isoSPI pads are 11.8 mm from the next pads, with 2.2 mm pads.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.
