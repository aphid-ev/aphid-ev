---
id: ayys.zm
title: Order, assemble and tag the revA CAN/USB board
status: open
priority: P1
created: "2026-11-24T17:32:34.303021120Z"
updated: "2026-11-24T17:32:34.303021120Z"
tags:
  - can-usb
  - hw
  - manual
---

## Summary
The revA layout is finished but no board exists yet. The bench check `ayys.dz` needs a built board.

## Steps
1. Follow "Releases" in the README: check the files of `just fab can-usb` in JLCPCB's preview, push the tag `can-usb-hw-revA`, order from the draft release and publish it. In the preview, look at the rotation of U1 to U4 and D1 and at the position of J2.
2. Assemble one or more boards. Check the 3.3 V rail and the power LED before connecting a probe.
3. Set the option bytes (wiki, Option bytes) so PB8/BOOT0 doesn't start the ROM bootloader.

## Expected result
A powered revA board with 3.3 V ± 3 %, the power LED on, and the STM32G431 reachable over SWD on the STDC14 connector.