---
id: 6duk.qm
title: Define the parameter model and protocol
status: open
priority: P1
created: "2026-11-22T10:53:27.339508961Z"
updated: "2026-12-22T12:47:49.731975Z"
tags:
  - crates
---

## Summary
A shared crate for configuration: how a parameter is identified, typed, bounded and stored in flash, and the CAN protocol the manager uses to list, read and write them on any ECU.

## Component
A new crate in `crates/`, and a wiki page for the protocol.

## Decisions
Approved by the user on 2026-12-22.
- **Identity:** each ECU has fixed 16-bit parameter IDs that are never reused. The ECU reports type, unit, bounds and default itself, so the app can handle parameters it does not know.
- **CAN identifiers:** requests on `0x700` + node ID, answers on `0x710` + node ID. This fills the range reserved on the `ev-can` page.
- **Saving:** a write takes effect in RAM at the next step. A separate save command stores the parameters in flash, in two alternating pages with a CRC.
- **Safety:** an ECU refuses a write to a safety-relevant parameter, such as the BMS cell limits, unless the contactors are open. Reads always work.

## Acceptance criteria
- [ ] Parameters carry a type, unit, default and bounds; writes outside the bounds are refused by the ECU.
- [ ] A write to a safety-relevant parameter is refused unless the contactors are open, with a host test.
- [ ] The protocol has encode and decode functions with pinned-bytes tests and a round trip against a fake ECU.
- [ ] `just host ci` passes.

## Edge cases
- An app talking to firmware with more or fewer parameters than it knows.
- Flash wear and a power loss during a write.

## Verification
`just host ci`; a wiki page documents the protocol.