---
id: gd8q.pm
title: Rename the monitor to supervisor in the shared crates and their users
status: done
priority: P1
created: "2027-01-01T14:58:56.148424361Z"
updated: "2027-01-01T15:09:24.455547521Z"
tags:
  - crates
  - vcm
  - manager
  - safety
depends_on:
  - gd8q.tu
attempts: 1
---

## Summary
Types, constants, variables, comments and texts: for example `MonitorState` to `SupervisorState`, `MainToMonitor` to `MainToSupervisor`, `EcuType::VcmMonitor` to `EcuType::VcmSupervisor`, and the names of the faults that the manager shows. The generated table of the faults follows, with the page that includes it.

## Acceptance criteria
- [ ] Fault codes, CAN IDs, node IDs, ECU types and message bytes are the same, and no expected value in a test changes except a name.
- [ ] Only names change in the logic.

## Verification
`just host ci`, the builds of every firmware and `just bootloader ci`.