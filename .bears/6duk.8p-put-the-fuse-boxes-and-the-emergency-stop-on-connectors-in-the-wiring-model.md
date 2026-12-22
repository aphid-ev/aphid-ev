---
id: 6duk.8p
title: Put the fuse boxes and the emergency stop on connectors in the wiring model
status: done
priority: P1
created: "2026-11-23T18:12:37.763020Z"
updated: "2026-12-22T17:37:47.222744048Z"
tags:
  - wiring
  - site
attempts: 1
---

## Summary
A harness view only draws a conductor whose both ends are on connectors. The primary fuse box, the rear EV fuse box, the 12 V battery and the emergency stop have none in the model, so every fused 12 V feed, both relay control lines, the heavy battery and DC-DC leads and the interlock lead from the emergency stop into the front pack are missing from the harness drawings. `undrawn_conductor` does not flag them.

## Component
`wiring/components/lv/primary_fuse_box.wb`, `ev_fuse_box.wb`, `e_stop.wb`, `lv_battery.wb`, the harness views in `wiring/looms/`, and the `cab-loom` and `rear-loom` wiki pages.

## Settled
- The emergency stop is the latching Auspicious LEB22-1/C, one NC contact.
- The interlock loop goes from the junction box straight to the VCM. The Leaf service manual lists no interlock pins on the inverter (TMS-25). The user puts the inverter back if measuring it finds a circuit.
- The APEX pins are assumed to run in the order of the fuses, A at the right on Littelfuse drawing OL-880073. Check with a meter before crimping.
- The Eaton cavity layout is from Eaton's 15300 data sheet and Prolec data sheet 9004, pages 11 and 12. The relay stud feeds pin 86 only, not pin 30.
- A sealed cavity takes one wire, so the switch feed, the EV-signal output and the EV control each split at a splice.

## Acceptance criteria
- [x] Every port of both fuse boxes, the battery and the emergency stop is on a connector or stud with a pin.
- [x] Every fused feed, relay control line and interlock lead appears in a harness view.
- [x] The notes on the `cab-loom`, `rear-loom` and `wiring` pages that say these leads are not drawn are removed.
- [x] `just wiring check` passes and the site builds.

## Verification
`just wiring check`, `just wiring render`, `just site build`.