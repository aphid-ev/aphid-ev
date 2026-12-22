---
id: msjn.fm
title: Approve the BMS design before the schematic
status: open
priority: P1
created: "2026-12-22T17:51:42.446275208Z"
updated: "2026-12-22T17:51:42.446275208Z"
tags:
  - manual
  - bms
  - hw
  - safety
depends_on:
  - msjn.fr
  - msjn.e7
---

## Summary
The user reads the design on the `bms` page and approves it. After this the schematic starts from a blank sheet.

## Steps
- Check the isolation, the contactor outputs and the coil clamp first.
- Check that the bench test showed nothing that changes the master.

## Expected result
No open question is left in the epic, and the KiCad tasks in `n7j9` are ready to start.
