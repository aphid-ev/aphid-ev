---
id: thmn
title: "M3: Finalize the bootloader and the flashing tool"
type: epic
status: done
priority: P1
created: "2026-11-22T10:51:40.495571138Z"
updated: "2027-01-01T14:37:51.991009414Z"
tags:
  - bootloader
  - crates
  - manager
depends_on:
  - 6duk
  - ayys
---

## Goal
Any ECU can be reflashed over CAN through the dongle from a computer, and a bad or interrupted update never leaves it unrecoverable.

## Scope
- The bootloader for every MCU family chosen in M1, one cargo feature each.
- Image validation before the jump: an image header or trailer with length, CRC and version, which fixes the flash layout every application links against.
- Node IDs per ECU from M1.
- The programming device's side of the protocol as a UI-free library in the manager's core, with a CLI over `can-usb-host`, tested against a fake bus.
- The `bootloader` wiki page, with its tables generated from `crates/boot-protocol`.

Out of scope: the GUI for updates (M4).

## Decisions
- The protocol is frozen once a bootloader is in an ECU. Extend it compatibly.
- Bootloaders are flashed with a probe; applications over CAN.
- The VCM main MCU's bootloader is on CAN2, the bus of the service socket. The monitor is updated through the main MCU (`thmn.9y`, 2026-12-30).
- After a power-on the bootloader waits 50 ms, and 500 ms in the VCM monitor, so that a power cycle can always rescue a node (`thmn.vj`, 2026-12-30).
- The image header says which type of ECU the image is for (`thmn.rm`, 2026-12-30).
- One bootloader, not a small primary that loads a secondary into RAM. The primary would still need the clock, the pins, CAN, the block transfer and the image check, so the parts most likely to lock a node out would stay in it. If a bootloader ever has to be replaced over CAN, an application that carries the new one and writes it can do that. It is not built until it is needed (2026-12-30).
- The flash pages of the bootloader are not write-protected, so that such an application stays possible (2026-12-30).

## Safety
An ECU must stay in the bootloader when its application fails validation, so it can always be reflashed. The bootloader never erases its own region.

## Acceptance
- [x] `just bootloader ci` builds every family.
- [x] Image validation and the update sequence are covered by host tests, including an interrupted update.
- [x] The flash layout is the same in the bootloader, every application's `memory.x` and the image tool.

This covers the STM32G4 boards: both MCUs of the VCM, and the BMS. The bootloader for the STM32U5 of the display is `c89b.rq`. The checks on hardware are in `6y59.2k` and `qg2z.bd`.

## Verified on hardware
- On every MCU family: flash `can-echo` over CAN with the CLI, see it echo, then interrupt an update halfway and recover by reflashing.