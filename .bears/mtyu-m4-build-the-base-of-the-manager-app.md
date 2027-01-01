---
id: mtyu
title: "M4: Build the base of the manager app"
type: epic
status: open
priority: P1
created: "2026-11-22T10:51:40.513175370Z"
updated: "2027-01-01T16:44:16.984375808Z"
tags:
  - manager
depends_on:
  - thmn
---

## Goal
A program that finds the CAN/USB interface, shows what is on the bus and which ECUs are present, edits their parameters and updates their firmware. It is a window by default, and a command line with the same functions for automation and agents. Later epics add pages for each ECU to the window.

## Scope
- `apps/manager-core`: everything that is not about drawing or printing, tested without hardware.
- `apps/manager`: the window, with GPUI and gpui-kit. The pages are the ECUs, the firmware update, the parameters and the bus.
- `apps/manager-cli`: the command line.
- A simulated car and the replay of a recorded log, in both programs.

Not in this epic:
- Live data, faults and calibration of the VCM, and the messages on EV-CAN (`zeyx`, M7). The pages for the batteries (`vtzz`, M10).
- A simulated car that drives (`zeyx.dy`, M7).
- Sending arbitrary frames from the manager. `can-usb` has commands for the bench.
- Windows, installers and signing.

## Decisions
Decided by the user on 2027-01-01:
- The window uses GPUI and gpui-kit, as Granit does, and not egui. `apps/display-sim` stays on egui. The live plot is tried first (`mtyu.j8`, `mtyu.uj`).
- The window and the command line are two programs on one library, so that the command line builds without GPUI.
- An agent uses the command line: `--json`, documented exit codes, and `--yes` to confirm a change. There is no MCP server.
- One program at a time has the interface. The window has a Disconnect button. The command line ends with an error when it cannot connect to the car.
- The simulated car is part of this epic. It answers scans, parameter requests and updates.
- Only the user runs the manager, on a MacBook and a Linux machine. Windows is left out for now.
- The design of the window is approved by the user before its pages are built (`mtyu.xe`).
- The approved design is a proposal and not a specification. A task may deviate from it when there is a good reason, such as complexity or bad usability, and says so in its pull request.
- A changed parameter goes to the ECU at once. Saving it in the ECU is always a separate step.
- The window shows values in the unit that is most convenient for the user, such as Nm and not mNm. It rounds an entered value to what the protocol can carry.
- The window has only a dark theme for now.

Decided earlier:
- Never open a real interface or write to an ECU unless the user starts it.
- A release build contains the parameter tables and the sealed firmware images, all from one commit. There is no manifest and no separate bundle file (2026-12-30).
- An update is offered and never forced. The manager works with older and newer firmware as `mtyu.45` describes (2026-12-30).
- All units and the manager share one major version, and an incompatible Aphid-CAN message gets a new identifier (`mtyu.sy`, 2026-12-30).

## Safety
None directly. A firmware update can leave an ECU without an application, so the flow stays resumable and never skips verification. The ECU checks every parameter write itself. A simulated car and a replayed log are always marked, so that nobody takes them for the real car.

## Acceptance
- [ ] `just host ci` covers the core, the command line and the window without hardware.
- [ ] The window and the command line build on Linux and macOS in CI.
- [ ] Every function of this epic can be tried with the simulated car.
- [ ] The command line can do everything that the window does in this epic.

## Verified on hardware
- `mtyu.q7`: find a node running `can-echo`, update it from the window, and see the new version reported.
