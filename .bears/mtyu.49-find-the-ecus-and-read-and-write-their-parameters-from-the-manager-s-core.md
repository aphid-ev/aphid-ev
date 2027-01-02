---
id: mtyu.49
title: Find the ECUs and read and write their parameters from the manager's core
status: done
priority: P1
created: "2026-12-30T11:29:11.900077576Z"
updated: "2027-01-02T09:56:52.152223814Z"
tags:
  - manager
depends_on:
  - mtyu.48
attempts: 1
---

## Summary
The service tool's side of the parameter protocol, and a scan that shows which ECUs are on the bus and which version they run. The protocol and the ECU's side are in `crates/parameters`.

## Component
`apps/manager-core` and `apps/manager-cli`.

## Acceptance criteria
- [x] A client sends one request at a time, waits for the answer with the same command and ID, and repeats the request when none comes. It covers every command of the protocol.
- [x] The scan gives each node that `boot-protocol` names one of these states: running, with its firmware version, protocol version, fingerprint and unsaved changes; in its bootloader; or no answer.
- [x] A node that does not answer a parameter request is probed as in `update.rs`, an **Erase flash** with the wrong key, to find one in its bootloader.
- [x] The command line has `scan`, and commands to list, read, write and save parameters, with the rules of `mtyu.48`. A refusal is printed in words. `scan` ends with code 3 when no ECU answers.
- [x] The app has one place that gives the parameter table for an ECU type. An ECU without a table can still be scanned.
- [x] Host tests against the simulated ECUs of `mtyu.sh`: a lost answer, each refusal, a parameter that the firmware does not have, and a node in its bootloader.

## Implementation notes
- `Table<N>` has a length in its type. The app needs a view that hides the length, such as a slice of `Parameter`. The VCM has its table in `vcm_control::settings`. That of the BMS comes with `2h7v.q4`.
- The client sends through the session of `mtyu.zy`, so that it does not stop the listeners.
- The VCM supervisor has no parameters and is not on Aphid-CAN. The VCM main MCU answers the version request for node 4. When it does not answer, the scan shows the version as unknown.

## Edge cases
- Traffic from the ECUs between a request and its answer.
- An answer to an earlier, repeated request.
- An ECU with a later protocol version. Show its version and do not write to it.

## Verification
`just host ci`.

## Not verifiable here
A real ECU. The bench check of the VCM's parameters covers it.