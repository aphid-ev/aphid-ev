---
id: thmn.9y
title: Build the bootloader for the pins of each VCM MCU, with the main MCU on CAN2
status: done
priority: P1
created: "2026-12-30T11:29:11.867190283Z"
updated: "2026-12-30T13:22:07.932620393Z"
tags:
  - bootloader
  - vcm
  - safety
depends_on:
  - thmn.6u
attempts: 1
---

## Summary
The service socket only has CAN2, but the bootloaders of both VCM MCUs use CAN1, so the VCM cannot be updated from the socket. The main MCU's bootloader moves to CAN2. The monitor only has CAN1 and is updated through the main MCU, see the gateway task in `6y59`. The user agreed on 2026-12-30.

The monitor drives the standby pin of the main MCU's CAN1 transceiver, and a pull-up holds it in standby otherwise. The monitor's bootloader therefore has to drive the pin low, or the gateway loses the bus as soon as the monitor resets.

## Component
`ecus/bootloader`, its `justfile`, `AGENTS.md` and `README.md`, the `bootloader`, `vcm` and `vcm-electrical` wiki pages.

## Acceptance criteria
- [ ] The bootloader for the VCM main MCU is on CAN2. The user suggested on 2026-12-30 to change the pins of the board instead of the bootloader. CAN2 moves to FDCAN1 on PB8 and PB9, the pins of every other board, and CAN1 to PB12 and PB13. `ybgz.8f` changes the schematic.
- [ ] The bootloader for the VCM main MCU drives `POWER_HOLD`, PA8, within the 90 ms on the `vcm-electrical` page. Without it the VCM switches off during an update.
- [ ] The bootloader for the VCM monitor drives `CAN1_STB` low from its start, before it sends **Wakeup**.
- [ ] SAFE PWR stays off in the monitor's bootloader. The code never drives that pin high.
- [ ] The monitor's bootloader leaves its output to the reset pin of the main MCU released. A monitor that held it could stop the main MCU, and with it the only way to update the monitor.
- [ ] Before the jump, the pins are left so that the VCM keeps its supply until the application drives them. The wiki says how.
- [ ] `just bootloader ci` builds every board, and each stays within 8 KiB. The sizes are reported before and after.
- [ ] The wiki no longer says that both MCUs are updated over CAN1.

## Implementation notes
- `thmn.6u` added a cargo feature per board and `src/board.rs`. The pins of each board belong there.
- Take the pins from `ecus/vcm/hardware`. The table in `ybgz.qx` was only a suggestion.
- `Can::new` in `src/can.rs` keeps FDCAN1, GPIOB and the alternate function fixed. `state_application` does not reset GPIOA on the main MCU, so `POWER_HOLD` stays high until the application drives it.
- Bootloaders in the field cannot be updated over CAN, so this has to be in the first VCM.

## Safety
With `CAN1_STB` low the main MCU can send on CAN1 while the monitor is not supervising it. The monitor's bootloader has SAFE PWR off, so the contactors cannot close.

## Verification
`just bootloader ci`, `just site build`.

## Not verifiable here
The pins and the hold of the supply on the board. The bench task for updates from the service socket in `6y59` covers them.