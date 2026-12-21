---
id: thmn.89
title: Let the programming device reset an application into its bootloader
status: open
priority: P1
created: "2026-12-21T23:20:22.023198582Z"
updated: "2026-12-21T23:20:22.023198582Z"
tags:
  - bootloader
  - crates
  - manager
---

## Summary
A new frame in `crates/boot-protocol` that asks a running application to reset, so an update starts without a power cycle. The task that skips the wait after a power-on depends on it, because a power cycle no longer catches a node then.

## Component
`crates/boot-protocol`, `ecus/bootloader/can-echo`, `apps/manager`, the `bootloader` wiki page.

## Acceptance criteria
- [ ] The frame is new and addressed to one node. No existing frame changes meaning.
- [ ] `can-echo` answers it with a software reset, after which the bootloader sends **Wakeup** and waits for a catch.
- [ ] `manager flash` sends it while it looks for the node, and an update of a running `can-echo` needs no reset by hand.
- [ ] A bootloader that is already in an ECU ignores the frame.
- [ ] Host tests for the frame, and for the update against the fake node.

## Edge cases
- The VCM and the BMS must refuse the request while a contactor is closed, and the display while the car moves. Their applications decide that, not the crate. The user confirms the conditions before each ECU handles the frame.

## Verification
`just host ci`, `just bootloader ci`.
