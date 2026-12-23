---
id: msjn.fm
title: Approve the BMS design before the schematic
status: open
priority: P1
created: "2026-12-22T17:51:42.446275208Z"
updated: "2026-12-23T12:58:12.122814215Z"
tags:
  - manual
  - bms
  - hw
  - safety
depends_on:
  - msjn.fr
  - msjn.kf
---

## Summary
The user reads the design on the `bms` page and approves it. After this the schematic starts from a blank sheet.

## Steps
- Check the isolation, the fuses and the open-input detection of the voltage measurement, the contactor outputs and the coil clamp first.

## Expected result
No open question is left in the epic, and the KiCad tasks in `n7j9` are ready to start.