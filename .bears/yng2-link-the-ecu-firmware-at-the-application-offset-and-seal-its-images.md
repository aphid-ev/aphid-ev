---
id: yng2
title: Link the ECU firmware at the application offset and seal its images
status: done
priority: P3
created: "2026-11-23T19:59:32.483566839Z"
updated: "2027-01-01T12:38:25.897415898Z"
tags:
  - vcm
  - bms
  - display
  - can-usb
  - bootloader
depends_on:
  - thmn.rm
attempts: 1
---

Only `ecus/bootloader/can-echo` runs under the bootloader. The VCM main and monitor firmware, the display firmware and the can-usb firmware link at `0x08000000` through embassy's `memory-x` feature, and are flashed with a debug probe. That is the plan until they are closer to done (decided while working on thmn.am).

When a firmware moves over:
- Drop `memory-x` and add a `memory.x` like `can-echo`'s: `FLASH` at `0x08002000`, the `.image_header` section at `0x200`, and `_stext` after it.
- Call `boot_protocol::image_header!` with the type of the ECU, see `thmn.rm`.
- Seal the ELF with `tools/boot-image` in the firmware's `build` recipe, and flash the sealed ELF in `flash`.
- Remove the matching bullet from the limitations on the `bootloader` wiki page.

This is a flash layout change for that firmware: a `!` commit that says the bootloader must be flashed first.

## Scope, 2027-01-01
The two VCM firmwares and `can-echo` are done here. The display moves with `c89b.rq`, which gives its chip a bootloader. The BMS has no firmware yet, and starts behind the bootloader. The CAN/USB interface has no CAN bootloader and stays at `0x08000000`.
