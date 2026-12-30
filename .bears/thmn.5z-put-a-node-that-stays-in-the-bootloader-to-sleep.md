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
- [ ] Decide with the user whether the VCM main MCU releases `POWER_HOLD` after the same time. Since `thmn.9y` its bootloader holds the supply on, so a VCM without a valid image drains the 12 V battery with the key off.

## Implementation notes
- The bootloader is built per board since `thmn.6u`. The pins that drive the transceiver belong in `src/board.rs`.
- Bootloaders in the field cannot be updated over CAN, so this has to be in the first BMS and display boards.

## Verification
`just bootloader ci`.
- The transceiver is a TJA1043, see "CAN transceiver" on the `bms` wiki page. The bootloader sets STB_N and EN high to use the bus. To sleep, it sets STB_N low with EN high for more than 50 us.
- Pull-ups cannot replace the pins: when the supply falls, a pull-up lifts STB_N and wakes the transceiver again. The TJA1043 has no time-out of its own for an MCU that does not put it to sleep.
