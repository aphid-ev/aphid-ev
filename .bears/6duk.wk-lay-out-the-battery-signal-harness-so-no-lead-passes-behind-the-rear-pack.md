---
id: 6duk.wk
title: Lay out the battery signal harness so no lead passes behind the rear pack
status: done
priority: P3
created: "2026-12-22T18:34:13.294116Z"
updated: "2026-12-22T18:34:33.900954549Z"
tags:
  - wiring
attempts: 1
---

## Summary
In the view "Battery signal harness" (`wiring/looms/tunnel.wb`) the rear pack sits mid-page with most of its pins facing left. The CAN2 leads to the VCM and the BMS ground lead start on those pins and pass behind the box to the right-hand column. The box of the CAN2 cable to the VCM is drawn between the two packs, where the cable does not run. wirebug 0.3.0 draws it the same way as 0.2.3.

## Acceptance criteria
- [x] Every conductor in the view is visible from pin to pin, with no lead behind a connector box.
- [x] Each cable box sits between the connectors its cable joins.
- [x] Every conductor is still drawn in a harness view: `just wiring check` passes.
- [x] The text in `rear-loom` matches the drawing, and `just docs` builds.