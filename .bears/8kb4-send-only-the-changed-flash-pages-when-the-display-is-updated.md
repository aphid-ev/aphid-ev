---
id: 8kb4
title: Send only the changed flash pages when the display is updated
status: open
priority: P3
created: "2027-01-01T11:23:38.495410116Z"
updated: "2027-01-01T11:23:38.495410116Z"
tags:
  - display
  - bootloader
  - crates
  - manager
depends_on:
  - c89b.85
---

## Summary
A fallback. Do this only if a full update of the display takes long enough to be annoying. The user decided that on 2027-01-01. Ask the user before starting.

The image for the round screen of 720 × 720 pixels is about 1.2 MB, by estimate. About 45 kB of it is code and the rest is bitmaps, which rarely change. At 21 to 26 kB/s a full update takes 45 to 60 s plus the erase. When only the code has changed, sending only the changed pages takes about 2 to 4 s. The manager compares a checksum of each flash page with its image, and erases and programs only the pages that differ.

## Component
`crates/boot-protocol`, `ecus/bootloader`, `apps/manager`, the linker script of `ecus/display/firmware`, the `bootloader` wiki page.

## Acceptance criteria
- [ ] The bootloader answers with the checksum of a flash page, and erases a given range of pages.
- [ ] The manager sends only the pages that differ, and says how many it skipped.
- [ ] With a node that does not know the new commands, the manager does a full update.
- [ ] The bitmaps have a fixed place in the flash, so that a change of the code does not move them.
- [ ] An update that stops halfway leaves an image that fails validation, and running it again finishes it.
- [ ] Host tests with the fake node for each of these.
- [ ] The size of the bootloader is reported before and after, and it still fits in 8 KiB.

## Implementation notes
- Measure a full update first. `c89b.rq` has the estimate.
- The protocol is frozen once a bootloader is in an ECU, but new frames may be added. This adds commands and changes none. A display that already has a bootloader needs a new one with a probe.
- The header page changes with every image, since it holds the CRC. Erase it first and program it last, so that a mix of old and new pages never validates.
- The CRC over the whole image in **Start application** is still the final check.

## Verification
`just bootloader ci`, `just host ci`, `just display ci-firmware`, `just site build`.

## Not verifiable here
The time of a full and of a partial update on the chip.