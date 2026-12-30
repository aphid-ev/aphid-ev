---
id: thmn.9y
title: Build the bootloader for the pins of each VCM MCU, with the main MCU on CAN2
status: open
priority: P1
created: "2026-12-30T11:29:11.867190283Z"
updated: "2026-12-30T11:29:11.867190283Z"
tags:
  - bootloader
  - vcm
  - safety
depends_on:
  - thmn.6u
---

## Summary
The service socket only has CAN2, but the bootloaders of both VCM MCUs use CAN1, so the VCM cannot be updated from the socket. The main MCU's bootloader moves to CAN2. The monitor only has CAN1 and is updated through the main MCU, see the gateway task in `6y59`. The user agreed on 2026-12-30.

The monitor drives the standby pin of the main MCU's CAN1 transceiver, and a pull-up holds it in standby otherwise. The monitor's bootloader therefore has to drive the pin low, or the gateway loses the bus as soon as the monitor resets.

## Component
`ecus/bootloader`, its `justfile`, `AGENTS.md` and `README.md`, the `bootloader`, `vcm` and `vcm-electrical` wiki pages.

## Acceptance criteria
- [ ] The bootloader for the VCM main MCU uses FDCAN2 on PB12 and PB13. The other G491 board, the BMS master, keeps FDCAN1 on PB8 and PB9.
- [ ] The bootloader for the VCM main MCU drives `POWER_HOLD`, PA8, within the 90 ms on the `vcm-electrical` page. Without it the VCM switches off during an update.
- [ ] The bootloader for the VCM monitor drives `CAN1_STB` low from its start, before it sends **Wakeup**.
- [ ] SAFE PWR stays off in the monitor's bootloader. The code never drives that pin high.
- [ ] The monitor's bootloader leaves its output to the reset pin of the main MCU released. A monitor that held it could stop the main MCU, and with it the only way to update the monitor.
- [ ] Before the jump, the pins are left so that the VCM keeps its supply until the application drives them. The wiki says how.
- [ ] `just bootloader ci` builds every board, and each stays within 8 KiB. The sizes are reported before and after.
- [ ] The wiki no longer says that both MCUs are updated over CAN1.

## Implementation notes
- A build per board instead of per MCU family also serves `thmn.6u` and `thmn.5z`, which need to know the board too. Choose one mechanism for all three.
- Take the pins from `ecus/vcm/hardware`. The table in `ybgz.qx` was only a suggestion.
- `Can::new` in `src/can.rs` has FDCAN1, GPIOB and the alternate function fixed. `state_application` resets every peripheral that the bootloader used, so FDCAN2 and the new pins belong there too. A reset of the GPIO port releases `POWER_HOLD`; the capacitor holds the converter for about 90 ms.
- Bootloaders in the field cannot be updated over CAN, so this has to be in the first VCM.

## Safety
With `CAN1_STB` low the main MCU can send on CAN1 while the monitor is not supervising it. The monitor's bootloader has SAFE PWR off, so the contactors cannot close.

## Verification
`just bootloader ci`, `just site build`.

## Not verifiable here
The pins and the hold of the supply on the board. The bench task for updates from the service socket in `6y59` covers them.