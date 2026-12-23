---
id: msjn.tp
title: Design the measurement board of the BMS
status: open
priority: P1
created: "2026-12-22T17:51:42.359661074Z"
updated: "2026-12-23T00:25:36.224160930Z"
tags:
  - bms
  - site
  - safety
depends_on:
  - msjn.uk
attempts: 1
---

## Summary
Design the board that measures the string current, `V_stack` and `V_out` at pack voltage and sends isolated analog signals to the master. The user chose a separate board on 2026-12-22, because no maker rates the ModICE header and the MX-150 for pack voltage.

## Component
`site/content/wiki/bms.md`, section "Measurement board". Other wiki pages only where this makes them untrue.
`wiring/components/battery/measurement_board.wb` if the connectors change.

## Acceptance criteria
- [ ] The current circuit covers the 350 A trip within its 100 ms with margin on the BAS-M-R0001-R-5.0 (100 micro-ohm, 35 mV at 350 A), with the AMC3302-Q1. The offset error in ampere and what it does to the state of charge over a day.
- [ ] `V_stack` and `V_out` each have their own AMC3330-Q1. `V_out` withstands -200 V and never reads as positive then.
- [ ] Divider values, their voltage rating per resistor, and the total error against the 5 V and 10 V comparisons on the `contactors` page. The starting point is five 1 Mohm resistors over 20 kohm.
- [ ] A broken cable to the master, a lost sensor and a dead isolated supply are all seen as unknown, never as 0 V. A floating but intact `V_out` still reads about 0 V, as the `contactors` page expects.
- [ ] A blown fuse or a broken lead on `V_stack` is found against the sum of the cells. On `V_out` it is found while the pack is closed and stored in the FRAM, as under "Broken `V_out` lead" on the `contactors` page. The user chose this on 2026-12-23 over a second `V_out` channel.
- [ ] The fuses break the pack's fault current. Estimate it from Zoe cell data and compare with the 10 kA of the Eaton 3250HVA. Whether the shunt pair needs fuses, and what they do to the reading.
- [ ] The divider's drain on a parked pack.
- [ ] Creepage and clearance on the board, from the Insulation section of the `bms` page and checked against IEC 60664-1, also to the aluminium case and across a blown fuse.
- [ ] Order numbers and stock for the 4-way and 2-way Phoenix GMSTB 7.62 plugs, their board headers, and gold Micro-Fit 3.0 parts.
- [ ] 3.3 V or 5 V for the supply from the master, and the filter at the master's ADC.
- [ ] Board size, mounting, the box, and a check that the leads are too short to reach another potential if they come loose.

## Implementation notes
- The AMC3302-Q1 has an offset of up to 50 uV, which is 0.5 A, and a gain error of up to 0.2 %. The AMC3330-Q1 has up to 0.3 mV and 0.2 %.
- The Littelfuse 885 is smaller, but breaks only 1500 A at 350 V DC and 100 A at 500 V DC. It needs a pulse-rated series resistor of about 5.6 ohm.
- The fuses are on the board and not at the taps, because the board is close to the shunt and the contactors.

## Verification
- `just site build`, and `just wiring check` if the model changes. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.
