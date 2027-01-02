---
id: mtyu.gx
title: Wake a sleeping node before the first request to it
status: done
priority: P2
created: "2026-12-23T15:04:53.668958941Z"
updated: "2027-01-02T13:02:26.246077677Z"
tags:
  - manager
depends_on:
  - mtyu.49
attempts: 1
---

## Summary
The BMS controllers and the display sleep until the TJA1043 sees its wake pattern on Aphid-CAN. About 0.4 % of the parameter requests do not have the pattern, and repeating such a request does not help, because the bits are the same. See "CAN transceiver" on the `bms` wiki page.

## Steps
- Before the first request to a node, send `Request::FirmwareVersion` and repeat it until the node answers or a time-out ends. By calculation, this request has the pattern for all 16 node IDs.
- Do the same again when a node has not answered for more than 5 s, because it may have gone to sleep.
- Choose the time-out so that it covers the start of the node, including the wait in its bootloader.

## Component
`apps/manager-core`.

## Acceptance criteria
- [x] A test against the fake bus with a node that ignores everything until it gets the firmware version request.
- [x] A node that never answers gives a clear error.
- [x] No new CAN message and no change to the VCM.

## Verification
`just host ci`. The wake pattern is calculated from the datasheet limits and not measured. Confirm it on the first BMS board.