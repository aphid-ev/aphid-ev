---
id: 6duk.pp
title: Write the parameter crate
status: done
priority: P1
created: "2026-12-22T13:42:46.899619Z"
updated: "2026-12-22T15:42:53.427323961Z"
tags:
  - crates
depends_on:
  - 6duk.qm
attempts: 1
---

## Summary
Implement the parameter model, the protocol and the storage format of the `parameters` wiki page in a shared crate. The user reviews this code on its own, so keep it in its own pull request.

## Component
A new `no_std` crate in `crates/`. No parameter tables of the ECUs: `6y59.py` and `c89b.e4` add those.

## Acceptance criteria
- [x] A parameter table holds the ID, name, unit, type, default and bounds of each parameter. A table with a repeated ID, or a default outside its bounds, does not compile.
- [x] Requests and answers encode and decode, with pinned-bytes tests.
- [x] The ECU side checks every write against its own table, and refuses a safety-relevant write and a restore of the defaults outside the safe state.
- [x] The store keeps two copies in a byte-addressed memory. Host tests cut the power after every byte of a save, and the old or the new values load each time.
- [x] Loading tells a blank memory from a damaged one.
- [x] A round trip against a fake ECU, with an app that has an older and a newer table.
- [x] `just host ci` passes.

## Implementation notes
- `vcm_control::config::Bounds` does the same job for one parameter and is not used yet. Replace it in `6y59.py`.
- Update the comment on `0x700` to `0x71f` in `crates/can2/src/lib.rs`.
- The wiki page is the specification. Ask before changing it.