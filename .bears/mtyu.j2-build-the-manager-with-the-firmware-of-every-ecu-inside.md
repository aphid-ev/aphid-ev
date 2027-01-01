---
id: mtyu.j2
title: Build the manager with the firmware of every ECU inside
status: open
priority: P2
created: "2026-12-30T11:29:48.617964870Z"
updated: "2026-12-30T11:29:48.617964870Z"
tags:
  - manager
  - ci
depends_on:
  - thmn.rm
  - mtyu.sy
  - yng2
---

## Summary
A release build of the manager contains the sealed image of every ECU, built from the same commit as the app. The parameter tables are already compiled into both, so there is no manifest and no separate bundle file. The user chose this on 2026-12-30.

## Component
`apps/manager`, its `justfile` module, the root `justfile`, `apps/README.md`.

## Acceptance criteria
- [ ] A `just` recipe builds and seals the firmware of the VCM main and supervisor, the BMS and the display, and then builds the manager with the images through `include_bytes!`.
- [ ] A normal build has no images and needs no Arm toolchain. `just host ci` stays as it is, and `manager flash <file>` works in both builds.
- [ ] The release build fails when an image is missing, does not validate, has the wrong ECU type or another version than its `Cargo.toml`.
- [ ] A command lists the embedded images with version, size and CRC.
- [ ] A host test covers the check of the images with made-up ones.

## Implementation notes
- The BMS image serves both BMS nodes.
- Until every ECU has firmware behind the bootloader, the recipe takes a list of the ones that do.
- A workflow that builds the app on a `manager-v*` tag is not part of this. Agents never create tags.

## Verification
The new recipe, `just host ci`.