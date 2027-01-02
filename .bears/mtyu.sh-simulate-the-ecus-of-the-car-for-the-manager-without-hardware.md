---
id: mtyu.sh
title: Simulate the ECUs of the car for the manager without hardware
status: done
priority: P1
created: "2027-01-01T16:41:30.609807351Z"
updated: "2027-01-02T00:22:57.045440242Z"
tags:
  - manager
  - site
depends_on:
  - mtyu.zy
attempts: 1
---

## Summary
No board exists yet, so the manager gets a simulated bus that anyone can start, in the command line and in the window. The simulated ECUs answer a scan, parameter requests and a firmware update. They do not simulate driving: that is `zeyx.dy`.

## Component
`apps/manager-core`, the `manager` wiki page.

## Acceptance criteria
- [x] A public module, not only built for tests, with the VCM main MCU, the VCM supervisor, both BMS controllers and the display on one simulated bus behind the `Bus` trait.
- [x] Each node has the states of today's `FakeNode`, and its application answers the parameter protocol through `parameters::Server`. The VCM uses `vcm_control::settings::TABLE`. The VCM main MCU answers the version request for the supervisor, as the real one does.
- [x] A node can be given an older or newer version, be in its bootloader, be asleep, or not exist. An update changes the version that it reports.
- [x] A saved parameter survives a simulated reset and an unsaved one does not.
- [x] The nodes send a few periodic messages of `crates/aphid-can` with valid counters and checksums, so that a bus view has something to show.
- [x] The tests of `update` use the same nodes. There is one fake node in the crate, not two.
- [x] A simulated session says that it is simulated, so that no program can show it as the car.

## Implementation notes
- Start from `fake.rs`. Keep its faults, such as lost answers and a power loss, for the tests.
- `display_control::demo` and `tools/battery-sim` already make Aphid-CAN messages. Reuse them if it is simple.
- An ECU without a parameter table, such as the display, answers as its firmware does.

## Verification
`just host ci`, `just site build`.
