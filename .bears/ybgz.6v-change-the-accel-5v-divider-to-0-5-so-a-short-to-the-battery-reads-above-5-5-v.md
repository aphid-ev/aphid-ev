---
id: ybgz.6v
title: Change the ACCEL 5V divider to 0.5 so a short to the battery reads above 5.5 V
status: done
priority: P1
created: "2026-12-21T14:30:29.331387Z"
updated: "2026-12-29T22:40:40.383474199Z"
tags:
  - manual
  - vcm
  - hw
  - safety
---

## Summary
Both MCUs measure ACCEL 5V through the same 22 kΩ over 33 kΩ divider as the accelerator signals, a ratio of 0.6. The ADC reference is VADC, 3.3 V, so the input reads full scale at 5.5 V, the upper limit of the monitor's supply check. A short of ACCEL 5V to the battery clamps the pin and reads as 5.5 V, so the monitor does not find it.

A ratio of 0.5 reads 5 V as 2.5 V and 5.5 V as 2.75 V, and full scale moves to 6.6 V, so any overvoltage reads above the limit.

## Component
The VCM schematic: the supply divider in front of the main MCU and in front of the monitor. The `vcm-electrical` wiki page.

## Acceptance criteria
- [ ] The supply divider of both MCUs has a ratio of 0.5, for example 33 kΩ over 33 kΩ, both 1 %. The signal dividers stay at 0.6.
- [ ] The filter at the ADC pin still has its corner near 120 Hz, or the page states the new one.
- [ ] `vcm-electrical` states the new divider, that 5 V reads as 2.5 V, and that the input reads full scale at 6.6 V. The paragraph saying a short to the battery is not found is replaced.
- [ ] `just vcm ci-hardware` passes.

## Implementation notes
- The firmware compares the readings at the sensor, so only `vcm_common::accelerator::SUPPLY_DIVIDER` has to change; see the follow-up task.
