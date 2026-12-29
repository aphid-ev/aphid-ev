---
id: qg2z.e8
title: Set the gain of the string current and check it with a reference meter
status: open
priority: P1
created: "2026-12-28T23:32:21.654674294Z"
updated: "2026-12-29T00:01:30.021233883Z"
tags:
  - bms
  - safety
  - manual
depends_on:
  - 2h7v.jk
---

## Summary
Each BSS-L100-001 has its measured resistance in the data matrix code on the part, to ±0.1 %. The gain of the string current comes from that value. A reference meter then checks the whole channel once. Each pack has its own shunt and its own gain, so do every step for both. With the gain left at 1.00, the trip at 350 A acts between 333 and 368 A.

## Steps
Follow "Calibration of the current" and "Current shunt" on the `bms` wiki page:
- Scan the code before the shunt is mounted, and write down all of its digits.
- Check with a meter that pins 3 and 4 of the connector on the shunt go to its two ends.
- Set the gain to 1.005 * 100000 / R2, with R2 in nΩ from digits 37 to 42.
- Let the BMS measure the offset with the contactors open.
- Pass a steady current through the shunt, as high as is practical, with a reference meter in the same circuit. Write down the accuracy of the meter.
- Repeat with the current in the other direction.

## Expected result
- The gain is between 0.95 and 1.06.
- The BMS and the meter agree within 2 % plus the error of the meter, in both directions. The sign is positive for a current out of the battery.
- The digits of the code, the gain and the date are on the `bms` wiki page.
- Do this before the first drive, and again when the shunt is replaced. When a BMS board is replaced, only repeat the check with the meter.
