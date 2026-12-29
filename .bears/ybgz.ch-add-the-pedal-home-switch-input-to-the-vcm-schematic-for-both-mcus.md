---
id: ybgz.ch
title: Add the pedal home switch input to the VCM schematic for both MCUs
status: done
priority: P1
created: "2026-12-26T13:59:15.505651724Z"
updated: "2026-12-29T22:40:40.371283315Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - putc
---

## Summary
An input for a microswitch at the rest stop of the accelerator lever, read by both MCUs. The reasons are on the `accelerator` wiki page, under Home switch. Do it before the inputs are routed in `ybgz.58`.

The user decided on 2026-12-26 that the switch replaces IO 2, and that its pin is beside the accelerator pins, because they all go to the PSC-360. The wiring model and the `vcm` page already have the new pinout.

## Pins on the header
- **ACCEL HOME:** plug A pin 15, beside ACCEL 2 on pin 14.
- **CRANK:** moves from plug A pin 15 to pin 20, where IO 2 was.
- **IO 2:** gone, with its low-side switch and read-back.

## Circuit
Draw the input on the accelerator sheet, and place its parts with the accelerator channels. The rest is a suggestion, also on the `vcm-electrical` page:
- **Circuit:** the switch closes to ACCEL GND at rest. Use 10 nF at the header and 1 kΩ from the main MCU's 3.3 V rail through a 1N4148W. Each MCU reads the pin through its own 10 kΩ, 100 nF and BAV99 to its own rail.
- **Monitor MCU:** PA12, pin 34. It is unconnected and 5 V tolerant.
- **Main MCU:** PA11. It is 5 V tolerant and on both the 100-pin and the 64-pin package, pin 45 on the latter.

When it is done, take ACCEL HOME out of the paragraph on the `vcm-electrical` page about what the schematic does not have, and correct the sentence on the `accelerator` page.

## Expected result
ERC is clean, both MCUs have the signal, and the header has the pinout of the wiring model.