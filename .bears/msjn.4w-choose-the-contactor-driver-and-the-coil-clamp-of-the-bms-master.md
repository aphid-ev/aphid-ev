---
id: msjn.4w
title: Choose the contactor driver and the coil clamp of the BMS master
status: done
priority: P1
created: "2026-12-22T17:51:42.384567119Z"
updated: "2026-12-23T13:13:05.716710053Z"
tags:
  - bms
  - site
  - safety
attempts: 1
---

## Summary
Choose the three low-side switches and the clamp for the energy of the coils on SAFE PWR.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.
`site/content/wiki/vcm-electrical.md`, section SAFE PWR.

## Acceptance criteria
- [x] Pick-up and holding current of the DCNHE250MFA-B and the DCNSEV30-B from their datasheets, and a switch that carries both. Compare discrete automotive low-side switches with the DRV8803 of the old schematic.
- [x] The outputs are off without a running MCU, in reset and in the bootloader.
- [x] Feedback for each output that shows an open coil, a short and a switch that does not open.
- [x] A clamp that keeps SAFE PWR within the ratings of the VNQ7050AJ when the VCM monitor cuts it, sized for the precharge coil.
- [x] The release time with the clamp, against the `contactors` page.
- [x] The SAFE PWR monitor input.

## Implementation notes
- `n7j9.rt` has the background, with the user's measurement on the main contactor.
- If the datasheet does not give the precharge coil's inductance, create a `manual` task for the measurement. Do not guess it.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Not found
The inductance of the DCNSEV30-B is in no source that could be opened. The clamps are designed for up to 1 H. The user plans to replace it with a contactor from the DCNHE series, and the new coil has to be checked against the design. The bench task is "Measure the contactor coils and their release time" under `n7j9`.
