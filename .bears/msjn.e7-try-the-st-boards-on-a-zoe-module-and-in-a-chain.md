---
id: msjn.e7
title: Try the ST boards on a Zoe module and in a chain
status: open
priority: P1
created: "2026-12-22T17:51:42.421923426Z"
updated: "2026-12-22T17:51:42.421923426Z"
tags:
  - manual
  - bms
  - hw
  - safety
depends_on:
  - msjn.zr
---

## Summary
Show that the board measures a real 8s2p module before the design depends on it.

## Steps
- Get two or three ST boards. Suggestion: one AEK-POW-BMSCCTX, which has the L9963T and stands in for the master's interface, and the rest AEK-POW-BMSCC.
- Wire the cells as in the table from the document check, with fused cell taps. One module is up to 34 V and can deliver a very high short-circuit current.
- Read the cells and the NTCs over isoSPI, from an STM32 board or ST's own demo.
- Chain the boards and read all of them. Then break the pair between two boards.

## Expected result
- All eight cells are within 10 mV of a meter, and both NTCs read a plausible temperature.
- Every board in the chain answers, and the broken pair is detected.
- The current from the module in sleep and while it converts.
- Whether the module's own cell-tap connector can be used, with its type and pinout. No source for it was found on 2026-12-22.
