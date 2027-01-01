---
id: 3f7b
title: Name the CAN buses EV-CAN and Aphid-CAN
type: epic
status: open
priority: P1
created: "2027-01-01T14:58:27.987703999Z"
updated: "2027-01-01T14:58:27.987703999Z"
tags:
  - crates
  - vcm
  - wiring
  - site
---

## Goal
Each CAN bus has one name everywhere. Today the OEM bus is called both CAN1 and EV-CAN, and the other one CAN2. On the main MCU of the VCM, CAN2 is on `FDCAN1` and CAN1 on `FDCAN2`, so the numbers mislead.

## Scope
The shared crates, every firmware, the bootloader, the apps and tools, the VCM's KiCad project, the wiring model, the wiki, the `AGENTS.md` files and the unfinished tasks. Finished tasks and old blog posts keep the old names.

## Decisions
The user decided on 2027-01-01:
- CAN1 is **EV-CAN**, the OEM bus to the inverter and the OBC/DC-DC. The crate `ev-can` keeps its name.
- CAN2 is **Aphid-CAN**, the bus between the DIY ECUs. The crate `can2` becomes `aphid-can`.
- In identifiers they are `ev_can` and `aphid_can`, in net names `EV_CAN_*` and `APHID_CAN_*`.
- `FDCAN1` and `FDCAN2` stay, because they are the chip's own names.
- Agents do the renames in KiCad.

## Safety
Only names change. No CAN ID, node ID, message byte, limit, timing or pin changes.

## Acceptance
- [ ] No CAN1 or CAN2 is left as the name of a bus outside finished tasks and old blog posts.
- [ ] Tests keep their expected bytes, and every component's checks pass.
- [ ] The netlist, ERC and DRC of the VCM differ only in names.

## Verified on hardware
Nothing.