---
id: ybgz.5f
title: Add an FRAM to the VCM's main MCU
status: open
priority: P1
created: "2026-12-22T13:42:46.918038Z"
updated: "2026-12-22T13:42:46.918038Z"
tags:
  - manual
  - vcm
  - hw
---

## Summary
The main application keeps its parameters in an FRAM, as on the `parameters` wiki page. The monitor has no parameters and no FRAM.

## Steps
- Choose the part, and use the same one on the VCM, the BMS master and the display. On SPI, choose a part with a device ID that the driver can read: a disconnected SPI chip otherwise reads like a blank one.
- Connect it to the main MCU, which has about 25 free pins. Leave room in the memory for a fault log and the operating hours.
- Update the `vcm-electrical` wiki page with the circuit and the pin count.

## Expected result
`just vcm erc` passes. Do this before the layout.