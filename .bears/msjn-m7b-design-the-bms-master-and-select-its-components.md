---
id: msjn
title: "M7b: Design the BMS master and select its components"
type: epic
status: open
priority: P1
created: "2026-12-22T17:51:42.318657672Z"
updated: "2026-12-22T17:51:42.318657672Z"
tags:
  - bms
  - hw
  - safety
  - site
---

## Goal
The user can open KiCad with a blank sheet and draw the BMS master and the measurement board without looking for parts or making design decisions.

## Scope
- The master: every circuit, its main components, the MCU pin allocation and a rough placement.
- The measurement board beside the shunt and the contactors: its circuits, components, connectors, fuses and the isolation barrier.
- The result goes on the `bms` wiki page, with a block diagram and a list of the main components.

Out of scope: the cell module board (`u7ek`), drawing the schematic and the layout (`n7j9`), firmware (`2h7v`), and any further change to the pinout in `wiring/` unless a task here shows that it is needed.

## Decisions
Made by the user on 2026-12-22:
- The master schematic starts from a blank sheet. Nothing in `ecus/bms/hardware/master` has to be kept.
- The cell monitoring is built around the ST L9963.
- The master has the L9963T, which is also the interface for the bench test of the cell module board in `u7ek`.
- The design and its approval do not wait for the cell module board or its bench test.
- The current and the two voltages are measured on a separate board in each pack, with an AMC3302-Q1 and two AMC3330-Q1. The master gets isolated analog signals and no pack voltage. One PCB for both packs, and the rear one has no current channel.
- The measurement board has SMD fuses on STACK+, STACK-, OUT+ and OUT-. A blown fuse means a new board. The board sits beside the shunt and both contactors, with short leads.
- The board is conformal coated in a covered box, not potted. The battery case is aluminium with a gasket.
- One isoSPI chain, not a ring. A broken wire makes the BMS request a controlled open after 500 ms.

Already settled in `6duk`:
- The connectors and the pinout in `wiring/components/battery/bms_master.wb`, one board for both packs, STM32G491 with 512 KB, an FRAM for the parameters, sleep with wake on CAN2.

## Facts found on 2026-12-22
From ST's datasheets (L9963E DS13636 Rev 12, L9963T DS13590 Rev 4) and TI's:
- The master needs an L9963T between SPI and isoSPI. It needs a 5 V supply and works with 3.3 V logic.
- The STM32G491 has no DFSDM or other sigma-delta filter peripheral. The AMC3306M05 on the wiki gives a bitstream that needs one. The AMC3302-Q1 has the same +/-50 mV input and an analog output.
- The AMC3330-Q1 has a +/-1 V input, so it can measure the reversed `V_out`, and its own isolated supply.
- The DCNHE250MFA-B draws 2.4 A when it starts at 12 V (Littelfuse datasheet). The DRV8803 of the old schematic can drive at most 2 A with one channel on, and 1 A with all four.

## Open questions
None.

## Safety
- The isolation between the pack and the 12 V side holds on every board and in every fault of a single part.
- The master can open its contactors whatever CAN2 or the cell modules do.
- The limits, times and reactions on the `safety` and `contactors` pages are the requirement. A task that finds that a circuit cannot meet one asks the user. It does not change the page.

## Acceptance
- [ ] Every circuit of the master and the measurement board has a chosen part and the reason for it on the `bms` page.
- [ ] The user has approved the design, and the KiCad tasks in `n7j9` match it.

## Verified on hardware
None in this epic. The master is brought up in `n7j9`, and the isoSPI chain is tested in `u7ek`.
