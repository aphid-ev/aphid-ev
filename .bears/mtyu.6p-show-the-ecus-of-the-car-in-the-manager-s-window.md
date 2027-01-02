---
id: mtyu.6p
title: Show the ECUs of the car in the manager's window
status: done
priority: P2
created: "2027-01-01T16:41:30.742555718Z"
updated: "2027-01-02T12:33:51.867139810Z"
tags:
  - manager
depends_on:
  - mtyu.d6
  - mtyu.45
attempts: 1
---

## Summary
The first page after connecting: every ECU with its state, its version and what the manager can do with it.

## Component
`apps/manager`.

## Acceptance criteria
- [x] The page scans after the user has connected and when the user asks for it.
- [x] Each ECU shows its name, whether it runs, is in its bootloader or does not answer, its version, its unsaved parameter changes and the result of `mtyu.45`.
- [x] The VCM supervisor shows its version, or that it is unknown.
- [x] Different major versions in the same car give a warning.
- [x] A replayed log shows that it cannot be scanned.
- [x] Headless tests with the simulated car: all present, one silent, one in its bootloader and one with another major version.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.

## Verification
`just host ci`, and a look at the page with the simulated car.
