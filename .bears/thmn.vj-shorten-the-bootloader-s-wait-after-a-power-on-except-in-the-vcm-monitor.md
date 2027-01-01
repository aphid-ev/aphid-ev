---
id: thmn.vj
title: Shorten the bootloader's wait after a power-on, except in the VCM monitor
status: done
priority: P1
created: "2026-12-21T23:20:22.034253936Z"
updated: "2027-01-01T14:08:29.188603618Z"
tags:
  - bootloader
  - crates
  - manager
depends_on:
  - thmn.89
  - thmn.56
  - thmn.9y
attempts: 1
---

## Summary
The bootloader waits 500 ms for **Catch bootloader** at every start. A BMS that wakes from sleep starts from a power-on and then misses the 500 ms that the VCM gives it.

On 2026-12-22 the user decided to skip the wait after a power-on. On 2026-12-30 the user changed that to a short wait. Without any wait, an application that runs and feeds the watchdog but ignores the reset request could only be replaced with a probe. With a short one, a power cycle always leads to a rescue.

| ECU | Wait after a power-on | Wait after any other reset |
| --- | --- | --- |
| VCM main, BMS, display | 50 ms | 500 ms |
| VCM monitor | 500 ms | 500 ms |

The monitor is reached through the main MCU, which has to pass its own wait, start its application and enter the service mode first.

## Component
`ecus/bootloader`, `crates/boot-protocol`, `apps/manager` (the update, the fake node and the help text of `flash`), the `bootloader` and `contactors` wiki pages.

## Acceptance criteria
- [x] With a valid image, the waits are the ones in the table. **Wakeup** is sent at the start of each.
- [x] Without a valid image the node stays in the bootloader after any reset.
- [x] The wait after a power-on belongs to the build for the board, with the mechanism of `thmn.9y`.
- [x] The reset flags are cleared before the application starts, so the next reset is not taken for a power-on. The application can still read the cause of the reset, or the wiki says that it cannot.
- [x] The choice of the wait is a function of the reset cause, the image check and the wait of the board in `crates/boot-protocol`, with host tests.
- [x] While it looks for a node, the manager sends **Catch bootloader** every 10 ms from the start, and not only after a **Wakeup**. The probe stays at 100 ms.
- [x] Host tests with a fake node that ignores the reset request and starts from a power-on with a wait of 50 ms: it is caught, also when its **Wakeup** is lost.
- [x] `manager flash` first asks the application to reset. When that does not work, it tells the user to switch the ECU off and on while it keeps trying.
- [x] The section "Planned: no wait after a power-on" on the wiki describes this instead, and how to rescue a node.
- [x] The size of the bootloader is reported before and after.

## Implementation notes
- The reset causes are in `RCC_CSR`. Take the flags from RM0440. A power-on sets the reset pin's flag too, so that flag alone does not mean a reset by the pin.
- `thmn.89` comes first, since the request is the normal way in.
- A BMS or the display is switched off by leaving CAN2 silent until it sleeps. The frames of the manager then wake it. An application that does not sleep either needs its 12 V removed.

## Safety
An application that hangs is reset by the watchdog of `thmn.56` and waits 500 ms. One that runs but ignores the request is caught after a power-on. What is left is a fault in the bootloader itself, which needs a probe.

The 50 ms come out of the 500 ms that a BMS has to report after it wakes. The `contactors` page calculates about 150 ms for the application.

## Verification
`just bootloader ci`, `just host ci`, `just site build`.

## Not verifiable here
The reset flags after a wake through the CAN transceiver, the time from the first CAN2 frame to the first fast status with the 50 ms, and whether a catch every 10 ms always hits the window. The bench check covers them.