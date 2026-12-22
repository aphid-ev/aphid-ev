---
id: 6duk.n3
title: Define the CAN2 messages and node IDs
status: done
priority: P1
created: "2026-11-22T10:53:27.324238745Z"
updated: "2026-12-22T10:48:49.057251Z"
tags:
  - crates
  - safety
depends_on:
  - 6duk.yw
attempts: 1
---

## Summary
A shared crate for the DIY bus: the node ID of every ECU, and the messages between the VCM and the BMS controllers (pack status, limits, contactor requests and states, faults), with periods and timeouts from the contactor specification.

## Component
A new crate in `crates/`, and a CAN2 section on the `ev-can` wiki page or a new page.

## Acceptance criteria
- [x] Every message has an encoder, a decoder and a pinned-bytes test.
- [x] Node IDs and message IDs do not collide with the boot protocol's ranges (`0x7d0`-`0x7ff`) or with the bus test identifiers `boot_protocol::BUS_TEST_ID` (`0x7cf`) and `BUS_TEST_ECHO_ID` (`0x7ce`), used by `can-usb ping` and `throughput`. A test checks both.
- [ ] `just host ci` passes. Not on macOS, where the `image_header!` test in `boot-protocol` does not compile. The rest passes there. The CI run on Linux has to confirm it.

## Implementation notes
- Everything the VCM acts on goes in the fast status, which is not multiplexed and has the 100 ms timeout: the limits, the open request, the trip and the faults. The BMS checks its own cells, so a stale multiplexed value never delays a reaction.
- Cell voltages and module temperatures may be multiplexed, a few values per frame with an index, for the VCM and the manager to log and show. The receiver keeps one `ecu_core::Fresh` per value, with a timeout of two to three multiplex cycles, and one `ecu_core::Heartbeat<()>` for the stream. The assembler is defined with the frames, not before.

- `crates/can2` exists since `c89b.cs`, with the frame format, the alive counter, the CRC and the two display messages from 0x600. Add the BMS messages and the node IDs to it, with identifiers below 0x600.
- A receiver has to tell the messages from the VCM and the service tool from those of the other nodes, because only the first two keep it awake. See "Sleep and wake on CAN2" on the `ev-can` page.

## Edge cases
- Units running different firmware versions on the same bus.

## Verification
`just host ci`; the wiki page lists the messages.
