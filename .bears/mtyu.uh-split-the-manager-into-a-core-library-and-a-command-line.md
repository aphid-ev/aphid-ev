---
id: mtyu.uh
title: Split the manager into a core library and a command line
status: done
priority: P1
created: "2027-01-01T16:41:30.566606071Z"
updated: "2027-01-01T20:58:23.147824340Z"
tags:
  - manager
  - ci
  - site
attempts: 1
---

## Summary
The manager becomes two programs on one library, so that an agent or a script can build and run the command line without GPUI. Today one crate, `apps/manager`, holds both the library and the command line.

## Component
`apps/`, `host.just` or a new `just` module, the root `justfile`, both `AGENTS.md` files that describe the apps, `apps/README.md`, the `bootloader` and `firmware` wiki pages.

## Acceptance criteria
- [x] `apps/manager-core` is the library: `bus`, `update`, `usb` and the fake bus.
- [x] `apps/manager-cli` is the program `manager-cli`, with the `flash` command as it is today.
- [x] `apps/manager` no longer exists after this task. `mtyu.j8` adds it again as the window.
- [x] A `just manager cli <arguments>` recipe runs the command line. `just host ci` still covers both crates.
- [x] `AGENTS.md` and `apps/AGENTS.md` say what each crate is for, and that the window uses GPUI and gpui-kit and not egui. `apps/display-sim` stays on egui.
- [x] Every `cargo run -p manager -- flash` in the repository names the new program.

## Implementation notes
- Move the files with `git mv`, so that their history stays.
- `just changelog manager` selects `apps/**` and needs no change.
- `mtyu.sy` compares major versions. The three crates of the manager have the same version.

## Verification
`just host ci`, `just site build`, and the new recipe with `--help`.
