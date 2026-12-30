---
id: ybgz.8f
title: Swap CAN1 and CAN2 on the main MCU in the VCM schematic
status: done
priority: P1
created: "2026-12-30T13:17:41.935866786Z"
updated: "2026-12-30T13:22:07.920650765Z"
tags:
  - manual
  - vcm
  - hw
  - bootloader
---

## Summary
The bootloader uses FDCAN1 on PB8 and PB9 on every board. The VCM main MCU is updated over CAN2, so CAN2 has to be on those pins. The schematic has CAN1 there and CAN2 on PB12 and PB13. The user suggested on 2026-12-30 to change the pins instead of the bootloader, because the board is not laid out yet.

Do it before the CAN signals are routed in `ybgz.58`. The bootloader build `vcm-main` from `thmn.9y` cannot be updated over CAN2 on a board without this swap.

## Steps
On the sheet `mcu.kicad_sch`, exchange the net labels at U1, the main MCU:

| Pin | Now | After |
| --- | --- | --- |
| PB8, 61 | CAN1_RX | CAN2_RX |
| PB9, 62 | CAN1_TX | CAN2_TX |
| PB12, 34 | CAN2_RX | CAN1_RX |
| PB13, 35 | CAN2_TX | CAN1_TX |

- Nothing changes on the sheets of the transceivers and the monitor MCU, or on the header.
- Update the PCB from the schematic. The user changed the schematic on 2026-12-30, so this is what is left.

## Expected result
`just vcm erc` passes, and the main MCU has CAN2 on PB8 and PB9 and CAN1 on PB12 and PB13.