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
The user can open KiCad with a blank sheet and draw the BMS master without looking for parts or making design decisions. The cell module board is chosen and tried on a real Zoe module.

## Scope
- The cell module: the ST AEK-POW-BMSCC. An own board is out of scope.
- The master: every circuit, its main components, the MCU pin allocation, the isolation barrier and a rough placement.
- The result goes on the `bms` wiki page, with a block diagram and a list of the main components.

Out of scope: drawing the schematic and the layout (`n7j9`), firmware (`2h7v`), and any change to the pinout in `wiring/` unless a task here shows that it is needed.

## Decisions
Made by the user on 2026-12-22:
- The master schematic starts from a blank sheet. Nothing in `ecus/bms/hardware/master` has to be kept.
- The cell monitoring is built around the ST L9963.
- The AEK-POW-BMSCC is the cell module for now. The user gets two or three ST boards to test that everything works. An own board may come later and is a separate decision.
- One isoSPI chain, not a ring. A broken wire makes the BMS request a controlled open after 500 ms.

Already settled in `6duk`:
- The connectors and the pinout in `wiring/components/battery/bms_master.wb`, one board for both packs, STM32G491 with 512 KB, an FRAM for the parameters, sleep with wake on CAN2.

## Facts found on 2026-12-22
From ST's datasheets (L9963E DS13636 Rev 12, L9963T DS13590 Rev 4, AEK-POW-BMSCC DB5513 Rev 2) and TI's:
- The L9963E measures 4 to 14 cells and runs from 9.6 V to 64 V. Eight cells between 2.7 V and 4.25 V give 21.6 V to 34 V.
- Cells 1, 2, 13 and 14 must be used. Unused cells are left out in adjacent pairs, and with the input parts fitted their connector pins are shorted.
- The AEK-POW-BMSCC is 70 x 45 mm and has an isoSPI transformer on both ports, five NTC inputs and 39 ohm balancing resistors, which is about 0.1 A per cell.
- The L9963E draws up to 50 uA from the cells in sleep, and tens of milliamps when it converts.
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
- [ ] Every circuit of the master has a chosen part and the reason for it on the `bms` page.
- [ ] The AEK-POW-BMSCC has measured all eight cells of a Zoe module, or is rejected with a reason.
- [ ] The user has approved the design, and the KiCad tasks in `n7j9` match it.

## Verified on hardware
- One AEK-POW-BMSCC on one Zoe module, compared with a meter.
