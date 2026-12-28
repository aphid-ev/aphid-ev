---
id: u7ek.3f
title: Try the ST boards on a Zoe module and in a chain
status: open
priority: P1
created: "2026-12-22T17:51:42.421923426Z"
updated: "2026-12-22T21:00:50.715119543Z"
tags:
  - manual
  - bms
  - hw
  - safety
depends_on:
  - u7ek.ap
  - n7j9
---

## Summary
Show that the L9963 measures a real 8s2p module, and that a chain of boards works with the L9963T on the BMS master.

## Steps
- Order two or three AEK-POW-BMSCC. This can be done at any time. The test itself needs an assembled BMS master from `n7j9`, and firmware on it that reads the chain.
- Wire the cells as in the table on the `bms` page, with fused cell taps. One module is up to 34 V and can deliver a very high short-circuit current.
- Read the cells and the NTCs over isoSPI through the L9963T on the master.
- Turn on the balancing of one cell with `BAL_AUTO_PAUSE` set and `T_CELL_SET` at 700 µs, and compare the readings of it and its neighbours with those before.
- Chain the boards and read all of them. Then break the pair between two boards.

## Expected result
- All eight cells are within 10 mV of a meter, and both NTCs read a plausible temperature.
- The balancing does not change a reading by more than 1 mV. See "Voltages while balancing" on the `bms` wiki page.
- Every board in the chain answers, and the broken pair is detected.
- The current from the module in sleep and while it converts.
- Whether the module's own cell-tap connector can be used, with its type and pinout. No source for it was found on 2026-12-22.

## Check for the BMS master
Use a Bourns SM91501AL between the L9963T and the chain, and look at the signal with six boards. ST does not list this transformer for the L9963T.
