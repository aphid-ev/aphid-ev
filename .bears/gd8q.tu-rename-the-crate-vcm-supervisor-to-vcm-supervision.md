---
id: gd8q.tu
title: Rename the crate vcm-supervisor to vcm-supervision
status: done
priority: P1
created: "2027-01-01T14:58:56.125931696Z"
updated: "2027-01-01T15:07:28.160499620Z"
tags:
  - crates
  - vcm
  - safety
attempts: 1
---

## Summary
Frees the name `vcm-supervisor` for the firmware. The type stays `Supervisor`. The module `monitor`, which has the checks on the main MCU, gets a name that says so.

## Acceptance criteria
- [ ] Only names change in the crate that cuts safe power.

## Verification
`just host ci` and `just vcm ci-firmware`.