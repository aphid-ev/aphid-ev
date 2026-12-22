---
id: 6duk.qm
title: Define the parameter model and protocol
status: done
priority: P1
created: "2026-11-22T10:53:27.339508961Z"
updated: "2026-12-22T13:46:48.546087Z"
tags:
  - crates
attempts: 1
---

## Summary
Specify the configuration of the ECUs: how a parameter is identified, typed, bounded and stored, and the CAN protocol the manager uses to read and write them. The specification is the `parameters` wiki page. The code is `6duk.pp`, which the user reviews on its own.

## Component
`site/`: the `parameters` page, and the pages that refer to it.

## Decisions
Made by the user on 2026-12-22.
- **Text stays off the bus.** Name, unit, default and bounds are in the shared crate, as `defmt` does with its strings. The ECU still checks every write.
- **CAN identifiers:** requests on `0x700` + node ID, answers on `0x710` + node ID.
- **Saving** is a separate command and is allowed at any time.
- **Safety:** a write to a safety-relevant parameter and a restore of the defaults need open contactors.
- **Storage** is an FRAM on the VCM and the BMS as well as on the display, not the MCU's flash.

## Acceptance criteria
- [x] The wiki page has the parameter table, the frames, the commands, the status codes and the storage rules.
- [x] The page covers an app and a firmware of different versions, and a power loss during a save.
- [x] `just site build` passes.
