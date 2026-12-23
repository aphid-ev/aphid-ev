---
id: msjn.fm
title: Approve the BMS design before the schematic
status: open
priority: P1
created: "2026-12-22T17:51:42.446275208Z"
updated: "2026-12-23T13:05:55.428476645Z"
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
- Check the isolation, the fuses and the open-input detection of the voltage measurement, the contactor outputs and the coil clamp first.
- Decide whether these open points can wait until after the schematic:
  - The fault current of the pack against the 10 kA of the fuse needs the module resistance (`n7j9.dp`).
  - The creepage distances come from TI SLUP419 and are not checked against IEC 60664-1.
  - The coil current of the DCNHE30PF12-F, and whether its contacts take the 40 A at the start of the precharge, need its datasheet.
  - The fuse values come from a search excerpt of Eaton ELX1440 and need a look in the PDF.
  - The size, the mounting and the cover of the board, and the length of the leads, wait for the battery.
- Order the AMC3330QDWERQ1 early. It had almost no stock on 2026-12-23.

## Expected result
No open question is left in the epic, and the KiCad tasks in `n7j9` are ready to start.