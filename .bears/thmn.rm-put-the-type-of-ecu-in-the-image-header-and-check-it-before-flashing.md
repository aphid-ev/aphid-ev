---
id: thmn.rm
title: Put the type of ECU in the image header and check it before flashing
status: done
priority: P1
created: "2026-12-30T11:29:11.856737904Z"
updated: "2026-12-30T13:02:14.865345952Z"
tags:
  - crates
  - bootloader
  - manager
  - safety
attempts: 1
---

## Summary
Nothing in an image says which ECU it is for. The VCM main MCU and the BMS masters are both an STM32G491 with the same flash layout, so a VCM image flashed into a BMS passes every check and runs with the wrong pins on a board that controls contactors. The reserved byte at `0x20f` of the image header gets the type of ECU, and the manager refuses an image that does not match the node. The user agreed on 2026-12-30.

## Component
`crates/boot-protocol`, `tools/boot-image`, `apps/manager`, `ecus/bootloader/can-echo`, the `bootloader` wiki page.

## Acceptance criteria
- [ ] The header holds an ECU type: VCM main, VCM monitor, BMS or display. `0xff` means that no type is given, as in an image from before this change.
- [ ] `image_header!` takes the type, and an ECU firmware cannot leave it out by mistake. `can-echo` states that it has none.
- [ ] `boot-protocol` says which type belongs to each node ID. Both BMS nodes have the same type.
- [ ] `manager flash` refuses an image of another type than the node, before it sends anything. It accepts an image without a type, which it says in its output, so that `can-echo` still works on any node.
- [ ] `boot-image` prints the type.
- [ ] Host tests for the encoding, each mismatch and an unknown value, which is refused.

## Implementation notes
- The check is in the manager and not in the bootloader. The bootloader has 8 KiB, and the manager is the only tool that flashes over CAN.
- The byte is already covered by the CRC, and the bootloader ignores it, so the protocol does not change.
- The VCM monitor gets node ID 4 in `thmn.6u`. Add `NodeId::VCM_MONITOR` here if that task is not done.

## Edge cases
- A probe flashes past this check. That is accepted.

## Verification
`just host ci`, `just bootloader ci`, `just site build`.