---
id: thmn.5z
title: Put a node that stays in the bootloader to sleep
status: open
priority: P2
created: "2026-12-21T23:13:34.278112751Z"
updated: "2026-12-21T23:13:34.278112751Z"
tags:
  - bootloader
---

## Summary
The BMS masters and the display switch their own supply on through the CAN transceiver and stay on until the MCU puts it to sleep; see "Sleep and wake on CAN2" on the `ev-can` wiki page. A node without a valid image stays in the bootloader and would drain the 12 V battery.

## Acceptance criteria
- [ ] The bootloader puts the transceiver to sleep when it has had no bootloader command for a set time. Choose the time with the user.
- [ ] Traffic on the bus wakes the node into the bootloader again.
- [ ] A board without a sleeping transceiver, such as the VCM and the CAN/USB interface, behaves as before.

## Implementation notes
- The bootloader is built per MCU family and not per board. It has to find out which pins drive the transceiver, or the hardware has to do the job.
- Bootloaders in the field cannot be updated over CAN, so this has to be in the first BMS and display boards.

## Verification
`just bootloader ci`.
- The transceiver is a TCAN1043A-Q1, see "CAN transceiver" on the `bms` wiki page. The bootloader sets nSTB high and then EN high to use the bus. To sleep, it sets nSTB low with EN high for more than 50 us.
- Pull-ups cannot replace the pins: when the supply falls, a pull-up lifts nSTB and wakes the transceiver again. In normal mode the transceiver's own time-out to sleep is off.
