---
id: thmn.vj
title: Start the application without the wait after a power-on
status: open
priority: P1
created: "2026-12-21T23:20:22.034253936Z"
updated: "2026-12-21T23:29:49.824274125Z"
tags:
  - bootloader
  - crates
  - manager
depends_on:
  - thmn.89
  - thmn.56
---

## Summary
The bootloader waits 500 ms for **Catch bootloader** at every start. A BMS that wakes from sleep starts from a power-on and then misses the 500 ms that the VCM gives it. The user decided on 2026-12-22 to skip the wait after a power-on and keep it after every other reset.

## Component
`ecus/bootloader`, `crates/boot-protocol`, `apps/manager` (the fake node and the help text of `flash`), the `bootloader` wiki page.

## Acceptance criteria
- [ ] With a valid image, a power-on starts the application without the wait. **Wakeup** is still sent.
- [ ] A reset by software, a watchdog or the reset pin waits 500 ms as before.
- [ ] Without a valid image the node stays in the bootloader after any reset.
- [ ] The reset flags are cleared before the application starts, so the next reset is not taken for a power-on. The application can still read the cause of the reset, or the wiki says that it cannot.
- [ ] The choice between waiting and starting is a function of the reset cause and the image check in `crates/boot-protocol`, with host tests.
- [ ] `manager flash` no longer tells the user to power-cycle the node.
- [ ] The size of the bootloader is reported before and after.

## Implementation notes
- The reset causes are in `RCC_CSR`. Take the flags from RM0440. A power-on sets the reset pin's flag too, so that flag alone does not mean a reset by the pin.
- `thmn.89` comes first. Until an application can be asked to reset, a power cycle is the only way to update a node without its reset pin.

## Safety
A valid image that hangs, or that never answers the reset request, can no longer be caught by a power cycle. Only a watchdog reset leads back to the wait, so `thmn.56` comes first: the bootloader starts the watchdog before the jump. An application that runs and feeds the watchdog but ignores the reset request still needs its reset pin or a probe. Bootloaders in the field cannot be updated over CAN.

## Verification
`just bootloader ci`, `just host ci`.

## Not verifiable here
The reset flags after a wake through the CAN transceiver, and the time from the first CAN2 frame to the first fast status. The bench check covers both.
