---
id: mtyu.45
title: Decide from the versions what the manager may do with each ECU
status: done
priority: P2
created: "2026-12-30T11:29:48.595886333Z"
updated: "2027-01-02T10:29:31.870499977Z"
tags:
  - manager
  - site
depends_on:
  - mtyu.sy
  - mtyu.49
attempts: 1
---

## Summary
The manager works with ECUs that run older or newer firmware, and offers an update without forcing it. The user agreed on 2026-12-30.

| ECU compared with the app | The app |
| --- | --- |
| Same version | Does everything |
| Older, same major version | Does everything, offers the update and marks the parameters that the ECU does not have |
| Newer, same major version | Does everything it knows, and suggests a newer app |
| Another major version | Shows the plain list of parameters only, without live data or guided procedures, and urges an update |
| In its bootloader | Offers to flash it |

## Component
`apps/manager-core` and `apps/manager-cli`, the `parameters` wiki page.

## Acceptance criteria
- [x] The rows of the table are an enum with what each allows as methods, and host tests for each row.
- [x] Below version 1.0.0 the rule of `mtyu.sy` applies.
- [x] `scan` shows the result for each ECU. It warns when the ECUs in the car do not have the same major version as each other.
- [x] A fingerprint that differs from the app's table at the same version is shown as a development build.
- [x] The section "App and firmware of different versions" on the wiki says the same.

## Implementation notes
- An older ECU is safe to configure: an ID never changes its meaning, and the ECU checks every write against its own table.
- The app compares with its own version, so a build without embedded firmware can do it too. The versions of the embedded images are used once they exist.

## Verification
`just host ci`, `just site build`.