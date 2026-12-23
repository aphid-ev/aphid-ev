---
id: msjn.kf
title: Measure the DC resistance of a Zoe cell module
status: open
priority: P1
created: "2026-12-23T12:57:53.632985062Z"
updated: "2026-12-23T12:57:53.632985062Z"
tags:
  - manual
  - bms
  - hw
  - safety
---

## Summary
The fuses on the BMS master must break a short across the whole cell stack. No source gives the resistance of the Zoe cells, so the fault current is only estimated, at 8.5 to 17 kA before the leads. The fuse breaks 10 kA.

## Steps
- Load one 8s2p module with a known current step, such as 50 A, at a high state of charge and room temperature.
- Measure the voltage at the module terminals just before the step and within 10 ms after it.
- Divide the voltage step by the current. Multiply by six for the pack.

## Expected result
The fault current at 204 V, with the sense leads, is below 10 kA. If it is not, the `bms` page needs another fuse or a series resistor.