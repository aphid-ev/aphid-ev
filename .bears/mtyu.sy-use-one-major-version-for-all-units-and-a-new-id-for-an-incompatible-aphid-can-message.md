---
id: mtyu.sy
title: Use one major version for all units and a new ID for an incompatible Aphid-CAN message
status: done
priority: P1
created: "2026-12-30T11:29:11.889581524Z"
updated: "2027-01-02T09:59:10.512248393Z"
tags:
  - crates
  - ci
  - site
attempts: 1
---

## Summary
The major version of one unit says nothing about another unit today, so the manager cannot tell whether the units in the car fit together. All units share one major version from now on. An Aphid-CAN message that changes in an incompatible way gets a new identifier, so a car with mixed versions sees a missing message and not a wrong value. The user agreed on 2026-12-30.

## Component
The root `AGENTS.md` and `justfile`, `crates/AGENTS.md`, the documentation in `crates/aphid-can`, the `aphid-can` and `parameters` wiki pages.

## Acceptance criteria
- [x] `AGENTS.md` says that the VCM main and supervisor, the BMS, the display and the manager have the same major version, and that a breaking change raises it in all of them in the same commit. The bootloader and the CAN/USB interface have their own versions.
- [x] `AGENTS.md` says that a new parameter is a minor change. Today it calls any change to a parameter breaking, which does not agree with the `parameters` page.
- [x] `crates/AGENTS.md` and the `aphid-can` page say that the identifier of an Aphid-CAN message keeps its meaning for good. An incompatible layout, scale or unit gets a new identifier, and the old one is not used again. A new use of reserved bits is compatible.
- [x] A recipe fails when the major versions in the `Cargo.toml` files differ, and CI runs it. Units without firmware yet are skipped.

## Implementation notes
- After `mtyu.uh` the manager is three crates: `manager-core`, `manager-cli` and `manager`. The recipe checks all of those that exist.
- Every unit is at 0.1.0. Say in `AGENTS.md` what holds before 1.0.0: the simplest is that no version below 1.0.0 is promised to work with another, and the manager treats another minor version like another major.

## Verification
The new recipe, once with a version changed by hand to see it fail. `just host ci`, `just site build`, and `actionlint` if a workflow changes.