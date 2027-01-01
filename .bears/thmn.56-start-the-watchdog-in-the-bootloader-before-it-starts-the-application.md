---
id: thmn.56
title: Start the watchdog in the bootloader before it starts the application
status: done
priority: P1
created: "2026-12-21T23:29:49.808789579Z"
updated: "2027-01-01T13:22:14.998774590Z"
tags:
  - bootloader
  - crates
depends_on:
  - 6y59.85
attempts: 1
---

## Summary
The bootloader starts the independent watchdog before the jump, so an application that hangs is reset and waits for a catch in the bootloader. Without it, a valid image that hangs could not be replaced over CAN once the wait after a power-on is gone. The user decided this on 2026-12-22.

## Component
`ecus/bootloader`, `ecus/bootloader/can-echo`, every firmware that starts behind the bootloader, the `bootloader` wiki page.

## Acceptance criteria
- [x] The bootloader starts the watchdog as the last step before the jump, and never while it erases or programs flash.
- [x] The time is long enough for the slowest application to start and reach its step loop. The wiki has the value and what it is based on.
- [x] `can-echo` and every firmware in `ecus/` feed the watchdog. A firmware that does not would be reset over and over.
- [x] A watchdog reset gives the 500 ms wait.
- [x] The size of the bootloader is reported before and after.

## Implementation notes
- The independent watchdog cannot be stopped once it runs. The application may only change its time.
- The step loop in `ecus/common` sets the time to 100 ms. The watchdog ignores a new time while it still takes over the last one. Wait in the bootloader until `IWDG_SR` reads 0 before the jump, or the application may keep the time of the bootloader.
- An application must be flashed with a version that feeds the watchdog before or together with the new bootloader.

## Verification
`just bootloader ci`, and `ci-firmware` for every ECU.

## Not verifiable here
The bench check flashes a sealed image that hangs, and replaces it over CAN without a probe.
