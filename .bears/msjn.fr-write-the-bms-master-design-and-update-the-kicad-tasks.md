---
id: msjn.fr
title: Write the BMS master design and update the KiCad tasks
status: in_progress
priority: P1
created: "2026-12-22T17:51:42.434354331Z"
updated: "2026-12-23T14:03:02.630196690Z"
tags:
  - bms
  - site
  - safety
depends_on:
  - msjn.f8
  - msjn.uk
attempts: 1
---

## Summary
Put the results together as one design that the schematic can be drawn from.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.
Also the tasks under `n7j9`.

## Acceptance criteria
- [x] A block diagram of the board with the isolation barrier, and one section per circuit with its parts, values and nets.
- [x] A list of the main components with manufacturer number, package and stock at the time.
- [x] The parts agree with each other: rails, logic levels, ADC ranges and the current budget.
- [ ] `n7j9` and its tasks describe the new design. Tasks that only patched the old schematic are changed or cancelled with the user's approval.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.