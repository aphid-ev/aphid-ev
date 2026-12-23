---
id: msjn.74
title: Choose the supply, the sleep circuit and the CAN transceiver of the BMS master
status: done
priority: P1
created: "2026-12-22T17:51:42.371936304Z"
updated: "2026-12-23T13:13:05.740756725Z"
tags:
  - bms
  - site
attempts: 1
---

## Summary
Design the path from the always-on 12 V to the 5 V and 3.3 V rails, switched by the CAN transceiver.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [x] Input protection against reverse polarity, load dump and the coil transients on the same battery.
- [x] A 5 V rail for the L9963T and a 3.3 V rail for the MCU, with a current budget that includes the isolated converters.
- [x] TJA1043 compared with TCAN1043 on stock, sleep current, dominant time-out and the INH output. The display (`c89b.sw`) uses the same part.
- [x] The sleep current of the whole board, added up.
- [x] The time from the first CAN frame to a running MCU, against the 500 ms for the first valid status.
- [x] How the bootloader gets the transceiver into normal mode (`thmn`).
- [x] What the outputs do in a brown-out: every contactor output is off.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Implementation notes
The `ev-can` page has the sleep rule. `n7j9.rt` is the KiCad task for this circuit.

## Not found
The stock of both transceivers could not be confirmed. The search results were old or had no date.
