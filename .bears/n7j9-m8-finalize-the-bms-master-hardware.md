---
id: n7j9
title: "M8: Finalize the BMS master hardware"
type: epic
status: open
priority: P1
created: "2026-11-22T10:52:13.873907220Z"
updated: "2026-12-22T17:51:42.521332456Z"
tags:
  - bms
  - hw
  - safety
depends_on:
  - 6duk
  - msjn
---

## Goal
BMS master boards for the front and rear packs, drawn, built and brought up.

## Scope
- The master in `ecus/bms/hardware/master`: clean ERC and DRC, current shunt and isolated ADC, contactor coil drivers, CAN2.
- Ordering, assembly and bring-up. Tag `bms-hw-revA`.

Out of scope: the cell module board (`u7ek`).

Mostly manual.

## Decisions
- Shunt BAS-M-R0001-R-5.0 with an AMC3306M05 isolated ADC, as on the `bms` page.
- Neither BMS is an end of CAN2: the VCM and the driver display have the terminations (`c89b`). Leave the 120 ohm resistor on the CAN sheet of the master unfitted.
- The CAN transceiver has a sleep mode and switches the board's supply, with the same part as the driver display (`n7j9.yb`).
- The master moves from the STM32G491CC to the STM32G491CE, the 512 KB part the VCM main MCU also uses.

## Safety
Isolation between the pack and the LV side holds on the board. The master can open its contactor whatever CAN2 says.

## Acceptance
- [ ] `just bms ci-hardware` passes for the master.
- [ ] Bring-up checklist completed for the front and the rear board.

## Verified on hardware
- Shunt current against a reference; isolation tested before connecting a pack.