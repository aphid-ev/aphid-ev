---
id: mtyu.sz
title: Decode and count the messages on Aphid-CAN in the manager's core
status: done
priority: P2
created: "2027-01-01T16:41:30.802350152Z"
updated: "2027-01-02T15:06:23.418009175Z"
tags:
  - manager
depends_on:
  - mtyu.48
  - mtyu.u3
attempts: 1
---

## Summary
The core keeps a list of what is on the bus: every identifier with its name, sender, latest content and rate. The command line shows it, also from a log.

## Component
`crates/aphid-can`, `apps/manager-core`, `apps/manager-cli`, `tools/wiki-tables`, `bms-control` and the BMS firmware, the `manager`, `aphid-can` and `contactors` wiki pages.

## Acceptance criteria
- [x] Each identifier has its last data, the number of frames, its rate and the time since the last one.
- [x] A message of `crates/aphid-can` shows its name, its sender and its decoded fields with units. Frames of the parameter and the bootloader protocol show the node and the command.
- [x] A frame that fails its checksum or repeats its counter is counted and marked. An unknown identifier is shown with its bytes.
- [x] The load of the bus in percent, the bus errors and the lost frames.
- [x] Recording to a file in the format of `can_usb_host::log`, started and stopped while the list goes on.
- [x] The fields of each message have a description, and their place and format in the frame. The tables on the `aphid-can` wiki page are made from them, and a test compares them with the decoder.
- [x] One identifier always has the same fields. The cell temperatures have a message of their own, apart from the cell voltages.
- [x] `manager-cli bus` listens for a given time and prints the list, and takes `--replay <log>`. It sends nothing.
- [x] Host tests: each kind of frame, a wrong checksum, a repeated counter, a message that stops, and a recording that is read back.

## Implementation notes
- The names and units of the fields belong to the type of the message in `crates/aphid-can`, not to the manager. If `Debug` is not good enough for that, add what is missing there.
- The messages on EV-CAN are not decoded here. They come with M7.

## Verification
`just host ci`, and the build of every firmware that uses `crates/aphid-can` if that crate changes.
