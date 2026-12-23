---
id: msjn.tp
title: Design the pack voltage measurement and choose the connectors of the BMS master
status: in_progress
priority: P1
created: "2026-12-22T17:51:42.359661074Z"
updated: "2026-12-23T12:58:12.110308216Z"
tags:
  - bms
  - site
  - safety
depends_on:
  - msjn.uk
attempts: 2
---

## Summary
Design the circuits on the BMS master that measure the string current, `V_stack` and `V_out` at pack voltage, and choose the connectors of the board. On 2026-12-23 the user replaced the separate measurement board and the ModICE header with one bare board.

## Component
`site/content/wiki/bms.md`, sections "Current and voltage measurement" and "Connectors". Other wiki pages only where this makes them untrue.
`wiring/components/battery/bms_master.wb` for the connectors and their pins, and the `pinouts` page if they get a pinout view.

## Acceptance criteria
- [x] The current circuit covers the 350 A trip within its 100 ms with margin on the BAS-M-R0001-R-5.0 (100 micro-ohm, 35 mV at 350 A), with the AMC3302-Q1. The offset error in ampere and what it does to the state of charge over a day.
- [x] `V_stack` and `V_out` each have their own AMC3330-Q1. `V_out` withstands -200 V and never reads as positive then.
- [x] Divider values, their voltage rating per resistor, and the total error against the 5 V and 10 V comparisons on the `contactors` page. The starting point is five 1 Mohm resistors over 20 kohm.
- [x] A lost amplifier and a dead isolated supply are both seen as unknown, never as 0 V. A floating but intact `V_out` still reads about 0 V, as the `contactors` page expects.
- [x] A blown fuse or a broken lead on `V_stack` is found against the sum of the cells. On `V_out` it is found while the pack is closed and stored in the FRAM, as under "Broken `V_out` lead" on the `contactors` page. The user chose this on 2026-12-23 over a second `V_out` channel.
- [ ] The fuses break the pack's fault current. Estimate it from Zoe cell data and compare with the 10 kA of the Eaton 3250HVA. Whether the shunt pair needs fuses, and what they do to the reading.
- [x] The divider's drain on a parked pack.
- [ ] Creepage and clearance on the board, from the Insulation section of the `bms` page and checked against IEC 60664-1, also to the aluminium case and across a blown fuse.
- [ ] Order numbers and stock for the 4-way and 2-way Phoenix GMSTB 7.62 plugs and their board headers.
- [ ] Order numbers and stock for the Micro-Fit 3.0 headers, plugs and gold terminals. The user approved the pins in the model on 2026-12-23. Check the current per pin against Molex PS-43045.
- [x] 3.3 V or 5 V for the supply of the amplifiers, and the filter at the ADC.
- [ ] Board size, mounting, the cover, and a check that the leads are too short to reach another potential if they come loose.

## Implementation notes
- The AMC3302-Q1 has an offset of up to 50 uV, which is 0.5 A, and a gain error of up to 0.2 %. The AMC3330-Q1 has up to 0.3 mV and 0.2 %.
- The Littelfuse 885 is smaller, but breaks only 1500 A at 350 V DC and 100 A at 500 V DC. It needs a pulse-rated series resistor of about 5.6 ohm.
- The fuses are on the board and not at the taps, because the board is close to the shunt and the contactors.

## Verification
- `just site build`, and `just wiring check` if the model changes. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Left to do on 2026-12-23
- The fuse is chosen, but the fault current needs the module resistance from `msjn.kf`.
- Check the creepage against the text of IEC 60664-1. Only the extract in TI SLUP419 has been read.
- Order numbers for the Micro-Fit parts, and stock for all connectors, the amplifiers and the fuse. Molex's and Eaton's sites refuse automated downloads. The fuse values come from a search excerpt of ELX1440 and need a look in the PDF.
- The size, mounting and cover of the board, and the length of the leads.