---
id: gd8q
title: Name the VCM's second MCU the supervisor
type: epic
status: done
priority: P1
created: "2027-01-01T14:58:28.005643933Z"
updated: "2027-01-01T15:11:11.692103273Z"
tags:
  - crates
  - vcm
  - bootloader
  - site
  - safety
depends_on:
  - 3f7b
---

## Goal
The second MCU of the VCM has one name everywhere. Today the MCU, its firmware and its messages are called monitor, and its application crate and main type supervisor. The chip does more than watch: it cuts safe power, takes the main MCU off EV-CAN and can reset it.

## Scope
The shared crates, the VCM firmwares, the bootloader, the manager, the tools, the VCM's KiCad project, the wiring model, the wiki, the `AGENTS.md` files and the unfinished tasks. Finished tasks and old blog posts keep the old name.

## Decisions
The user decided on 2027-01-01:
- The MCU and its firmware are the **supervisor**, `vcm-supervisor`.
- The library is `vcm-supervision`, beside `vcm-control`. Cargo refuses two local packages with the same name and version, so it cannot share the name of the firmware.
- Net names use `SPV` in place of `MON`. `SUP` would read as supply.
- "Monitor" stays where it means something else: `BusMonitor` in the CAN/USB interface, cell monitoring in the BMS, and the plain verb.
- Agents do the renames in KiCad.

## Safety
The epic touches the code that cuts safe power. Only names change: no fault code, limit, timing, message byte or pin. Each diff is checked for a change in logic.

## Acceptance
- [ ] No "monitor" is left as the name of the MCU, its firmware or its messages outside finished tasks and old blog posts.
- [ ] Tests keep their expected bytes, and every component's checks pass.
- [ ] The netlist, ERC and DRC of the VCM differ only in names.

## Verified on hardware
Nothing.