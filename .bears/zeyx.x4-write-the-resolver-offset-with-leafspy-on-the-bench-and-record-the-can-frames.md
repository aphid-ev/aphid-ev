---
id: zeyx.x4
title: Write the resolver offset with LeafSpy on the bench and record the CAN frames
status: open
priority: P1
created: "2026-12-30T11:29:48.629096855Z"
updated: "2026-12-30T11:29:48.629096855Z"
tags:
  - manual
  - vcm
  - safety
depends_on:
  - zeyx.rv
---

## Summary
Write the number from the motor to the inverter with a tool that is known to do it, and record the frames so that the manager can do the same. Change the tool if the video in `zeyx.rv` shows a better one. It is not known whether LeafSpy works with only the inverter on the bus.

## Steps
1. Connect the inverter to 12 V on the bench, without high voltage, with the bus terminated at both ends.
2. Connect the CAN/USB interface and the OBD adapter for LeafSpy Pro to the same bus. The adapter needs CAN H, CAN L, ground and 12 V.
3. Start a log with the `can-usb` command line.
4. Read the offset that the inverter has, and write it down.
5. Write the number of this motor, and read it back.
6. Switch the inverter off and on, and read it again.
7. Stop the log. Repeat steps 4 and 5 once more with a log of its own, to tell a fixed answer from one that changes, such as a key.

## Expected result
- The inverter keeps the new number after a power cycle.
- The `inverter` wiki page has the old and the new number, and which frames read and write it.
- The logs are saved where the task for the manager can use them as test data.
- If LeafSpy does not find the inverter, the page says what it sent and what was missing.