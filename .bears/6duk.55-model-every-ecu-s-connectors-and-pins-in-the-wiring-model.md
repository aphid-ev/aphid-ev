---
id: 6duk.55
title: Model every ECU's connectors and pins in the wiring model
status: done
priority: P1
created: "2026-11-22T10:53:27.308439893Z"
updated: "2026-12-22T13:30:20.892906Z"
tags:
  - wiring
depends_on:
  - 6duk.w3
  - 6duk.hj
attempts: 2
---

## Summary
Finish the harness in `wiring/` so every ECU's connector has its pins assigned. The boards are then designed to this pinout.

The VCM is done: its 34 signals and four spare I/O are on the two 20-way plugs of the 40-position ModICE ME-MX header in `wiring/components/lv/vcm.wb`, and the `vcm`, `vcm-requirements` and `pinouts` pages carry the pinout. Both BMS controllers are done: they share one pinout on the same header, in `wiring/components/battery/bms_master.wb`. The dongle connects to CAN2 at an OBD-2 service socket under the dash, `wiring/components/lv/obd_socket.wb`. The user makes the adapter cable.

## Component
`wiring/`, and the wiki pages that embed its drawings.

## Acceptance criteria
- [x] Every signal into the VCM is on a named connector pin.
- [x] Every signal into both BMS controllers is on a named connector pin.
- [x] Every signal into the dongle is on a named connector pin.
- [x] `just wiring check` passes and the site builds with the rendered drawings.

## Implementation notes
- The user decides the pinout; ask before assigning a pin the schematic or wiki does not already fix.
- The pin assignment in each schematic is the reference. Report every place where the model and a schematic disagree.
- The VCM schematic disagrees with the model until `ybgz.9k` is done: it has the 24-position header, one brake input and three contactor low-side outputs, and lacks the gear, interlock, relay, lamp and charge inlet signals.
- The BMS master schematic is old and is not the reference. The user redraws it to the pinout in the model, in M8.
- A header contact of the ModICE ME-MX carries 10 A. Check each BMS controller's supply and contactor currents against that, and gang pins where needed, as on the VCM.

## Verification
`just wiring check`, `just docs`.