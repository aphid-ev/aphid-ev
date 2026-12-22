---
id: msjn.tp
title: Choose the current and voltage measurement of the BMS master
status: open
priority: P1
created: "2026-12-22T17:51:42.359661074Z"
updated: "2026-12-22T17:51:42.359661074Z"
tags:
  - bms
  - site
  - safety
---

## Summary
Choose the isolated circuits for the shunt current, `V_stack` and `V_out`. The old schematic has none of them.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.
`site/content/wiki/batteries.md` also names the shunt ADC.

## Acceptance criteria
- [ ] The current circuit covers the 350 A trip within its 100 ms with margin on the BAS-M-R0001-R-5.0 (100 micro-ohm, 35 mV at 350 A). Compare the AMC3302-Q1, the AMC3306M05-Q1 with a bitstream filter in software, and the current input of the first L9963.
- [ ] The offset error in ampere and what it does to the state of charge over a day.
- [ ] `V_stack` and `V_out` each have their own isolated channel, because STACK- and OUT- are at different potentials. `V_out` withstands -200 V and never reads as positive then.
- [ ] Divider values, their voltage rating per resistor, and the total error against the 5 V and 10 V comparisons on the `contactors` page.
- [ ] A lost sensor, a broken wire and a dead isolated supply are all seen as unknown, never as 0 V.
- [ ] The divider's drain on a parked pack.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.
