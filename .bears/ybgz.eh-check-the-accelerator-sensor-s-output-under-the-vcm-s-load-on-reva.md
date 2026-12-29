---
id: ybgz.eh
title: Check the accelerator sensor's output under the VCM's load on revA
status: open
priority: P2
created: "2026-12-13T14:22:19.539111845Z"
updated: "2026-12-13T14:22:19.539111845Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - ybgz.2d
---

## Context
Each accelerator channel of the VCM has a 10 nF capacitor at the header and two dividers of 22 kΩ over 33 kΩ, one for each MCU. That loads each output of the Piher PSC-360 with 27.5 kΩ and 10 nF. No PSC-360 datasheet we could find gives a minimum load resistance or a maximum capacitive load for the analog outputs.

Decided on 2026-12-13: build revision A with these values and change them if the sensor cannot drive the load.

## Steps
- Measure ACCEL 1 and ACCEL 2 at the sensor, at rest and at full pedal, with the VCM unplugged and then plugged in. A change of more than a few millivolts means the load matters.
- Look at both outputs on an oscilloscope with the VCM plugged in, for ringing or oscillation from the 10 nF.
- If the resistive load is too heavy, fit higher divider values. Keep the ratio of 0.6 for the four dividers of ACCEL 1 and ACCEL 2. The two of ACCEL 5V load only the regulator and stay at 0.5, so that a short to the battery reads above 5.5 V. Higher values raise the leakage error of the BAV99 clamps and lower the filter corner in proportion.
- If the capacitive load is the problem, fit a smaller header capacitor.
- Record the measured values, and any changed part values, on the `vcm-electrical` wiki page and in the schematic.

## Expected result
The sensor outputs read the same with and without the VCM connected, and the schematic and the `vcm-electrical` page have the values that are fitted.