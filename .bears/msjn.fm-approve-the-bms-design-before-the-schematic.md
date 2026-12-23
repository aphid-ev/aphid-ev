---
id: msjn.fm
title: Approve the BMS design before the schematic
status: done
priority: P1
created: "2026-12-22T17:51:42.446275208Z"
updated: "2026-12-23T15:11:11.445393095Z"
tags:
  - manual
  - bms
  - hw
  - safety
depends_on:
  - msjn.fr
---

## Summary
The user reads the design on the `bms` page and approves it. After this the schematic starts from a blank sheet.

## Steps
- Check the isolation, the resistors in the voltage leads and the open-input detection of the voltage measurement, the contactor outputs and the coil clamp first.
- Decide whether these open points can wait until after the schematic:
  - The size, the mounting and the cover of the board, and the length of the leads, wait for the battery.
- Order the current amplifier early. The AMC3302DWER had three weeks of lead time at JLCPCB on 2026-12-23. The AMC3302QDWERQ1 fits too and was listed in stock.

## Expected result
No open question is left in the epic, and the KiCad tasks in `n7j9` are ready to start.