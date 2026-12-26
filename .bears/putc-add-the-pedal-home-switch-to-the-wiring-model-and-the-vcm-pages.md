---
id: putc
title: Add the pedal home switch to the wiring model and the VCM pages
status: done
priority: P1
created: "2026-12-26T13:59:26.107609293Z"
updated: "2026-12-26T14:10:19.388990019Z"
tags:
  - wiring
  - site
  - vcm
---

## Summary
The home switch in the wiring model, and on the wiki pages that describe the VCM's inputs. The schematic follows in `ybgz.ch`.

The user decided on 2026-12-26 that the switch replaces IO 2, that its pin is beside the accelerator pins, and that its wire runs with the accelerator signals.

## Component
`wiring/components/lv/vcm.wb`, `wiring/components/lv/pedal.wb`, `wiring/looms/pedal_branch.wb`, and the `vcm`, `vcm-electrical` and `accelerator` wiki pages.

## Acceptance criteria
- [x] ACCEL HOME is on plug A pin 15, beside ACCEL 2. CRANK moves from pin 15 to pin 20, and IO 2 is gone. The brake inputs keep pins 5 and 16, which are neither side by side nor facing.
- [x] The switch wire runs in the same cables and through the same connectors as the accelerator signals. The switch returns through ACCEL GND.
- [x] The branch connector is a 6-way Deutsch DT and the sensor connector is a 5-way.
- [x] The `vcm` page has the pins in the I/O table, and three spare I/O instead of four.
- [x] The `vcm-electrical` page describes the input, and no longer describes IO 2 as a low-side switch.
- [x] The `accelerator` page no longer says that the input is missing from the wiring model.

## Verification
- `just wiring check`, `just wiring render` and `just site build`.