---
id: mtyu.q7
title: Scan and update a node from the manager with the CAN/USB interface
status: open
priority: P2
created: "2027-01-01T16:41:30.841302540Z"
updated: "2027-01-01T16:41:30.841302540Z"
tags:
  - manager
  - manual
depends_on:
  - mtyu.rs
  - mtyu.ed
  - mtyu.gx
  - ayys.zm
---

## Summary
The first use of both programs on a real bus, with an ECU board or a development kit that runs the bootloader and `can-echo`.

## Steps
1. Connect the CAN/USB interface and the node to a terminated bus. Start the window with `just manager run` and connect.
2. Scan, and then update the node with another version of `can-echo` from the window.
3. Pull the USB cable in the middle of an update. Plug it in again, connect, and run the update once more.
4. Open the bus page while the echo node answers `can-usb throughput` from a second interface, if there is one.
5. With the window connected, run `just manager cli scan`. Disconnect in the window and run it again.
6. Run `just manager cli scan` without the interface, and with the interface but without a node. Look at the exit codes.
7. Time an update with `just manager cli flash`.
8. Repeat steps 1 and 2 on the MacBook.

## Expected result
- The window shows the node, and the new version after the update.
- The interrupted update succeeds the second time.
- The command line ends with code 3 and a clear message in step 5 while the window is connected, and in both cases of step 6.
- Note the time in step 7 on the `can-usb` or the `bootloader` wiki page.
