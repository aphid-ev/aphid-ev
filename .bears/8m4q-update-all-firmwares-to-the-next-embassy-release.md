---
id: 8m4q
title: Update all firmwares to the next embassy release
status: proposed
priority: P3
created: "2026-12-25T23:50:45.269212818Z"
updated: "2026-12-25T23:50:45.282092834Z"
tags:
  - can-usb
  - vcm
  - display
  - bootloader
depends_on:
  - c89b.vp
---

## Summary
Move every firmware to the embassy release that has the U5 DSI support, and the display off its pinned revision. On 2026-12-26 all of them are on the newest release, embassy-stm32 0.6.0, so there is nothing to update yet.

## Component
`ecus/*/firmware`, `ecus/bootloader/can-echo`.

## Acceptance criteria
- [ ] All firmwares use the same embassy versions from crates.io.
- [ ] `ci-firmware` passes for every ECU, and `just bootloader ci`.

## Implementation notes
- Wait for a release that contains the change from `c89b.vp`.
- Embassy's changelog has many breaking changes since 0.6.0, for example in the order of constructor arguments, in `Flash::new` and in low power.

## Not verifiable here
Behaviour on the boards. Each unit needs a check on hardware after the update.
