---
id: mtyu.j2
title: Build the manager with the firmware of every ECU inside
status: done
priority: P2
created: "2026-12-30T11:29:48.617964870Z"
updated: "2027-01-02T12:56:26.284245941Z"
tags:
  - manager
  - ci
depends_on:
  - thmn.rm
  - mtyu.sy
  - yng2
  - mtyu.uh
attempts: 1
---

## Summary
A release build of the manager contains the sealed image of every ECU, built from the same commit as the app. The parameter tables are already compiled into both, so there is no manifest and no separate bundle file. The user chose this on 2026-12-30.

## Component
`apps/manager-core`, `apps/manager-cli`, `apps/manager`, their `just` module, the root `justfile`, `apps/README.md`.

## Acceptance criteria
- [x] A `just` recipe builds and seals the firmware of the VCM main and supervisor, the BMS and the display, and then builds the window and the command line with the images through `include_bytes!` in `manager-core`.
- [x] A normal build has no images and needs no Arm toolchain. `just host ci` stays as it is, and `manager-cli flash <file>` works in both builds.
- [x] The release build fails when an image is missing, does not validate, has the wrong ECU type or another version than its `Cargo.toml`.
- [x] A command lists the embedded images with version, size and CRC.
- [x] A host test covers the check of the images with made-up ones.

## Implementation notes
- The user runs the release build on a Linux machine and a MacBook, and builds it there. It needs no installer and no signing.
- The BMS image serves both BMS nodes.
- Until every ECU has firmware behind the bootloader, the recipe takes a list of the ones that do.
- A workflow that builds the app on a `manager-v*` tag is not part of this. Agents never create tags.

## Verification
The new recipe, `just host ci`.