---
id: 9bgk
title: Move the CAN/USB firmware onto ecus/common where it fits
status: open
priority: P3
created: "2026-12-30T14:20:19.340669547Z"
updated: "2026-12-30T14:20:19.340669547Z"
tags:
  - can-usb
depends_on:
  - 6y59.85
---

## Summary
`ecus/can-usb/firmware/src/board.rs` has the same clock configuration as `ecu_common::Clock::config()`. Use the shared one, so the clocks are defined once.

## Component
`ecus/can-usb/firmware`.

## Acceptance criteria
- [ ] `board::config()` starts from `ecu_common::Clock::config()` and adds only the 48 MHz clock for USB.
- [ ] `.github/workflows/can-usb.yml` also runs when `ecus/common/` changes.
- [ ] The firmware works as before on the board.

## Implementation notes
- The CAN setup stays. The interface needs several bit rates, extended identifiers and its own bus-off recovery, which `ecu_common::BusMode` does not have.
- The step loop does not fit: the interface has no `Application`.
- If this turns out to save next to nothing, cancel the task.

## Verification
`just can-usb ci-firmware`.

## Not verifiable here
USB and CAN on the board.