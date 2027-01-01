---
id: n7j9
title: "M8: Finalize the BMS master hardware"
type: epic
status: open
priority: P1
created: "2026-11-22T10:52:13.873907220Z"
updated: "2026-12-23T12:31:48.847184114Z"
tags:
  - bms
  - hw
  - safety
depends_on:
  - 6duk
  - msjn
---

## Goal
BMS master boards for the front and rear packs, drawn from a blank sheet to the design on the `bms` wiki page, built and brought up.

## Scope
- The master in `ecus/bms/hardware/master`: clean ERC and DRC, isolated current and voltage measurement, isoSPI, contactor coil drivers, Aphid-CAN.
- Ordering, assembly and bring-up. Tag `bms-master-hw-revA`.

Out of scope: the cell module board (`u7ek`).

Mostly manual.

## Decisions
- Shunt BSS-L100-001 with an AMC3302-Q1, as on the `bms` page.
- Neither BMS is an end of Aphid-CAN: the VCM and the driver display have the terminations (`c89b`). Leave the 120 ohm resistor on the CAN sheet of the master unfitted.
- The CAN transceiver has a sleep mode and switches the board's supply, with the same part as the driver display (`n7j9.rt`).
- The master moves from the STM32G491CC to the 64-pin STM32G491RE (`msjn.f8`), with the 512 KB of the VCM main MCU.
- JLCPCB assembles the surface-mount parts. The user orders the through-hole connectors separately and mounts them (2026-12-23). The part list on the `bms` page has the stock at JLCPCB.

## Safety
Isolation between the pack and the LV side holds on the board. The master can open its contactor whatever Aphid-CAN says.

## Acceptance
- [ ] `just bms ci-hardware` passes.
- [ ] Bring-up checklist completed for the front and the rear boards.

## Verified on hardware
- `V_stack` and `V_out` are steady with the inverter running, because the ground of each amplifier is behind 200 kohm.
- Shunt current against a reference; isolation tested before connecting a pack.