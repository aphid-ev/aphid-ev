---
id: thmn.89
title: Let the programming device reset an application into its bootloader
status: done
priority: P1
created: "2026-12-21T23:20:22.023198582Z"
updated: "2026-12-30T13:31:04.353925728Z"
tags:
  - bootloader
  - crates
  - manager
attempts: 1
---

## Summary
A new frame in `crates/boot-protocol` that asks a running application to reset, so an update starts without a power cycle. The task that shortens the wait after a power-on, `thmn.vj`, depends on it. A power cycle then stays as the way to rescue a node that ignores the frame.

## Component
`crates/boot-protocol`, `ecus/bootloader/can-echo`, `apps/manager`, the `bootloader` wiki page.

## Acceptance criteria
- [ ] The frame is new and addressed to one node. No existing frame changes meaning.
- [ ] `can-echo` answers it with a software reset, after which the bootloader sends **Wakeup** and waits for a catch.
- [ ] `manager flash` sends it while it looks for the node, and an update of a running `can-echo` needs no reset by hand.
- [ ] The `bootloader` wiki page says when each ECU refuses the request.
- [ ] The bootloader ignores the frame. Older bootloaders need no thought: the user said on 2026-12-30 that no board is built yet.
- [ ] Host tests for the frame, and for the update against the fake node.

## Safety
The user decided on 2026-12-22:
- The VCM never resets in ready or active mode. Active is read as the Drive and Charge states of the `vcm` wiki page.
- A BMS never resets while a contactor is closed.

Each application checks its own condition when the request arrives, and a refused request has no effect later. The crate only defines the frame.

- In the On state the VCM opens the contactors and switches the EV relay off before it resets, so the charger and the inverter do not see their 12 V feed flicker. `6y59.kg` builds it.

The user decided on 2026-12-30 that the display refuses the request while the car moves.

## Edge cases
- `manager flash` cannot tell a refused request from a node that is not there. Say in its message that the car has to be out of ready mode with the contactors open.

## Verification
`just host ci`, `just bootloader ci`.
