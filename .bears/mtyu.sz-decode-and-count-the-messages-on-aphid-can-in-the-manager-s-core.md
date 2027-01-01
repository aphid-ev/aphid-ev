---
id: mtyu.sz
title: Decode and count the messages on Aphid-CAN in the manager's core
status: open
priority: P2
created: "2027-01-01T16:41:30.802350152Z"
updated: "2027-01-01T16:41:30.802350152Z"
tags:
  - manager
depends_on:
  - mtyu.48
  - mtyu.u3
---

## Summary
The core keeps a list of what is on the bus: every identifier with its name, sender, latest content and rate. The command line shows it, also from a log.

## Component
`apps/manager-core`, `apps/manager-cli`, the `manager` wiki page.

## Acceptance criteria
- [ ] Each identifier has its last data, the number of frames, its rate and the time since the last one.
- [ ] A message of `crates/aphid-can` shows its name, its sender and its decoded fields with units. Frames of the parameter and the bootloader protocol show the node and the command.
- [ ] A frame that fails its checksum or repeats its counter is counted and marked. An unknown identifier is shown with its bytes.
- [ ] The load of the bus in percent, the bus errors and the lost frames.
- [ ] Recording to a file in the format of `can_usb_host::log`, started and stopped while the list goes on.
- [ ] `manager-cli bus` listens for a given time and prints the list, and takes `--replay <log>`. It sends nothing.
- [ ] Host tests: each kind of frame, a wrong checksum, a repeated counter, a message that stops, and a recording that is read back.

## Implementation notes
- The names and units of the fields belong to the type of the message in `crates/aphid-can`, not to the manager. If `Debug` is not good enough for that, add what is missing there.
- The messages on EV-CAN are not decoded here. They come with M7.

## Verification
`just host ci`, and the build of every firmware that uses `crates/aphid-can` if that crate changes.
