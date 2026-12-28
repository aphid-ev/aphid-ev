---
id: qg2z.e8
title: Calibrate the gain of the string current with a reference meter
status: open
priority: P1
created: "2026-12-28T23:32:21.654674294Z"
updated: "2026-12-28T23:32:21.654674294Z"
tags:
  - bms
  - safety
  - manual
depends_on:
  - 2h7v.jk
---

## Summary
The shunt has a tolerance of ±5 %. Until the gain is calibrated, the trip at 350 A acts between 333 and 368 A, and the state of charge has an error of the same 5 %.

## Steps
Follow "Calibration of the current" on the `bms` wiki page:
- Let the front BMS measure the offset with the contactors open.
- Pass a steady current through the shunt, as high as is practical, with a reference meter in the same circuit. Write down the accuracy of the meter.
- Set the gain to the old gain times the current of the meter, divided by the current that the BMS shows.
- Repeat with the current in the other direction.

## Expected result
- The gain is between 0.95 and 1.05, and the two directions agree. A gain outside that range points to a wiring fault or a wrong shunt.
- The value and the date are on the `bms` wiki page.
- Do this before the first drive, and again when the shunt or the front board is replaced.