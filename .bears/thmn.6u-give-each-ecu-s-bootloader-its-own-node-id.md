---
id: thmn.6u
title: Give each ECU's bootloader its own node ID
status: done
priority: P2
created: "2026-11-22T09:23:05.901169192Z"
updated: "2026-12-30T13:13:59.101771885Z"
tags:
  - bootloader
depends_on:
  - 6duk.n3
attempts: 1
---

`NODE_ID` in `ecus/bootloader/src/main.rs` is 0 for every build, so every ECU answers the same catch and command frames and only one can be on the bus while flashing. Decide where the ID comes from (a build feature per ECU, a value in flash, strap pins) and define the assignment per ECU in a shared crate.

The two BMS boards are identical, and the pinout has a strap for this: PACK ID, pin A16, is tied to ground in the front pack and open in the rear pack.

The VCM monitor gets node ID 4, as `NodeId::VCM_MONITOR`. It is updated through the main MCU from CAN2, so it needs an ID of its own there. The user agreed to the gateway on 2026-12-30; the number 4 is a suggestion by Claude. `thmn.9y` needs a bootloader build per board anyway, for the pins. Use the same mechanism here.
