---
id: qg2z.bd
title: Check firmware updates of the BMS controllers and the display before they are enclosed
status: open
priority: P1
created: "2026-12-30T12:20:30.782962322Z"
updated: "2027-01-01T16:04:07.444210155Z"
tags:
  - manual
  - bms
  - display
  - bootloader
  - safety
depends_on:
  - thmn.vj
  - thmn.56
  - thmn.6u
  - yng2
  - 2h7v.xm
  - 2h7v.jq
---

## Summary
A node that cannot be updated over CAN has to be opened. For a BMS that means opening a battery pack. Check every way back into the bootloader on the bench, while the debug connector can still be reached. `6y59.2k` does the same for the VCM.

## Steps
Use low voltage only, with no cells connected. Do steps 1 to 6 for both BMS masters and the display.

1. Flash the bootloader with a probe, and do not write-protect its flash pages. Then disconnect the probe.
2. Connect every node and the CAN/USB interface to Aphid-CAN. Update one node with `manager flash --node <id> <image>`, with node 1 for the front BMS, 2 for the rear BMS and 3 for the display.
3. Pull the USB cable halfway through an update, switch the node off and on, and run the update again.
4. Flash an image that hangs, and replace it over CAN.
5. Flash an image that runs and feeds the watchdog but ignores the reset request. Update it with the steps under "Rescuing a node" on the `bootloader` wiki page.
6. Let a node with a valid image go to sleep, and start an update.
7. Request an update of a BMS while one of its contactor outputs is on.
8. Measure the time from the first Aphid-CAN frame to the first valid fast status of a BMS that wakes from sleep.

## Expected result
- Every update finishes without a probe, and the other nodes on the bus are not disturbed.
- The BMS with a contactor output on refuses the update and keeps the output.
- The first fast status comes within 500 ms, with the 50 ms wait of the bootloader included.
- The packs and the display are closed only after all of this works.