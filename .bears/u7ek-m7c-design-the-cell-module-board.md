---
id: u7ek
title: "M7c: Design the cell module board"
type: epic
status: open
priority: P1
created: "2026-12-22T21:00:25.785897852Z"
updated: "2026-12-22T21:00:25.785897852Z"
tags:
  - bms
  - hw
  - safety
  - site
---

## Goal
Every Zoe module in the car has a board that measures its cells and temperatures, balances the cells and reports to the BMS master over isoSPI.

## Scope
- The decision to buy the ST AEK-POW-BMSCC or to make an own board.
- A bench test of the L9963 on a real Zoe module and in a chain.
- If the board is made: its design, schematic, layout, ordering, assembly and bring-up. The KiCad project goes in `ecus/bms/hardware/slave`, which is empty today.

Out of scope: the BMS master (`msjn`, `n7j9`) and the firmware (`2h7v`).

The tasks after the make/buy decision are planned when it is made, because the two answers lead to different work.

## Decisions
Made by the user on 2026-12-22:
- The cell monitoring is built around the ST L9963, whether the board is bought or made.
- One isoSPI chain per pack, not a ring. A broken wire makes the BMS request a controlled open after 500 ms.
- The user orders two or three ST boards for testing. The L9963T on the BMS master is their interface to the MCU, so the bench test needs an assembled master.
- The master's design and approval do not wait for this epic.

## Facts found on 2026-12-22
From ST's datasheets (L9963E DS13636 Rev 12, AEK-POW-BMSCC DB5513 Rev 2):
- The L9963E measures 4 to 14 cells and runs from 9.6 V to 64 V. Eight cells between 2.7 V and 4.25 V give 21.6 V to 34 V.
- Cells 1, 2, 13 and 14 must be used. Unused cells are left out in adjacent pairs, and with the input parts fitted their connector pins are shorted.
- The AEK-POW-BMSCC is 70 x 45 mm and has an isoSPI transformer on both ports, five NTC inputs and 39 ohm balancing resistors, which is about 0.1 A per cell.
- The L9963E draws up to 50 uA from the cells in sleep, and tens of milliamps when it converts.

## Open questions
- Make or buy. The first task answers it.

## Safety
- The isolation between the pack and the 12 V side holds on every board and in every fault of a single part.
- The limits and times on the `safety` page are the requirement. A task that finds that a board cannot meet one asks the user. It does not change the page.

## Acceptance
- [ ] The user has decided to make or buy, and the reason is on the `bms` page.
- [ ] The L9963 has measured all eight cells and both NTCs of a Zoe module, or is rejected with a reason.
- [ ] A chain of boards works, and a broken pair is detected.

## Verified on hardware
- One board on one Zoe module, compared with a meter, and a chain of two or three boards read by the BMS master.

## Requirement from the BMS master
Each isoSPI port needs a transformer on the cell module board. The one on the master has functional insulation only, see "Transformer" on the `bms` wiki page. ST's AEK-POW-BMSCC has a transformer on both ports.
