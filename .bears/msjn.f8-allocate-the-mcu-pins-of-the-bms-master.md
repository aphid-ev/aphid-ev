---
id: msjn.f8
title: Allocate the MCU pins of the BMS master
status: in_progress
priority: P1
created: "2026-12-22T17:51:42.409668695Z"
updated: "2026-12-23T13:13:34.793431227Z"
tags:
  - bms
  - site
depends_on:
  - msjn.9q
  - msjn.74
  - msjn.4w
attempts: 1
---

## Summary
Give every signal of the master an MCU pin, and choose between the 48-pin STM32G491CE and the 64-pin STM32G491RE.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [ ] A pin table with every signal from the other tasks, the two auxiliary contact inputs, PACK ID, the FRAM, SWD, a status LED and test points. Alternate functions and ADC channels are checked against the datasheet.
- [ ] The input circuits for the auxiliary contacts and PACK ID (withstands 12 V).
- [ ] A 16 MHz crystal, which the shared bootloader expects. The old schematic has 8 MHz.
- [ ] The state of every output pin in reset and in the bootloader is safe.
- [ ] The package, with the number of spare pins.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.

## Signals from the design tasks
See the `bms` page for each circuit.
- Contactors: three switch inputs, three status outputs, safe power on an ADC input.
- L9963T: SCK, MISO, MOSI, NCS, BNE, TXEN, DIS.
- CAN transceiver: TXD, RXD, EN, nSTB, nFAULT. The bootloader has to drive EN and nSTB, so use the same pins as the display if possible.
- Amplifiers: two ADC pins for each of the three channels, and the shared DIAG line.
- The brown-out level is set to 4 in the option bytes.
