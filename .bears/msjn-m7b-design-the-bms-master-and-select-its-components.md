---
id: msjn
title: "M7b: Design the BMS master and select its components"
type: epic
status: open
priority: P1
created: "2026-12-22T17:51:42.318657672Z"
updated: "2026-12-23T12:48:40.487791360Z"
tags:
  - bms
  - hw
  - safety
  - site
---

## Goal
The user can open KiCad with a blank sheet and draw the BMS master without looking for parts or making design decisions.

## Scope
- The master, one bare board in each pack beside the shunt and the contactors: every circuit, its main components, the connectors, the MCU pin allocation and a rough placement.
- The current and voltage measurement on the same board: its circuits and the isolation barrier.
- The result goes on the `bms` wiki page, with a block diagram and a list of the main components.

Out of scope: the cell module board (`u7ek`), drawing the schematic and the layout (`n7j9`), firmware (`2h7v`), and any further change to `wiring/` beyond the connectors and pins that `msjn.tp` chooses.

## Decisions
Made by the user on 2026-12-23, replacing the separate measurement board and the ModICE enclosure:
- The BMS is one bare board per pack, with the pack voltage measurement on it. It does not use the ModICE enclosure or header.
- Phoenix GMSTB for the pack voltage and the shunt, Molex Micro-Fit 3.0 for the rest: a 4-way for each main contactor with its auxiliary contact, a 2-way for the precharge contactor and one main connector with a short stub to an MX-150 on the battery case.
- The board sits beside the shunt and the contactors. The batteries are not designed yet and are made to fit it, at about 110 x 125 mm.

Made by the user on 2026-12-22:
- The master schematic starts from a blank sheet. Nothing in `ecus/bms/hardware/master` has to be kept.
- The cell monitoring is built around the ST L9963.
- The master has the L9963T, which is also the interface for the bench test of the cell module board in `u7ek`.
- The design and its approval do not wait for the cell module board or its bench test.
- The current and the two voltages are measured with an AMC3302-Q1 and two AMC3330-Q1. Both packs have the same board. Until 2026-12-29 the rear one was to have no current channel, see `2h7v.z7`.
- No fuses on STACK+, STACK-, OUT+ and OUT-. Resistors at the connector limit the current, and the leads are short and double-insulated. This replaced the SMD fuses on 2026-12-23, because a fuse on the board does not protect the leads.
- The board is conformal coated under a cover, not potted. The battery case is aluminium with a gasket.
- One isoSPI chain, not a ring. A broken wire makes the BMS request a controlled open after 500 ms.

Already settled in `6duk`:
- The signals in `wiring/components/battery/bms_master.wb`, one board for both packs, STM32G491 with 512 KB, an FRAM for the parameters, sleep with wake on Aphid-CAN.

Made by the user on 2026-12-23: the CAN transceiver is the TJA1043T and not the TCAN1043A-Q1 of `msjn.74`. The other boards have the TJA1042, and JLCPCB has a large stock of it.

Made by the user on 2026-12-23 about the scope: the car is a one-off for leisure driving with an SFRO inspection. Parts do not need an automotive grade, and the creepage distances are not checked against the text of IEC 60664-1.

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
- The master can open its contactors whatever Aphid-CAN or the cell modules do.
- The limits, times and reactions on the `safety` and `contactors` pages are the requirement. A task that finds that a circuit cannot meet one asks the user. It does not change the page.

## Acceptance
- [ ] Every circuit of the board has a chosen part and the reason for it on the `bms` page.
- [ ] The user has approved the design, and the KiCad tasks in `n7j9` match it.

## Verified on hardware
None in this epic. The master is brought up in `n7j9`, and the isoSPI chain is tested in `u7ek`.