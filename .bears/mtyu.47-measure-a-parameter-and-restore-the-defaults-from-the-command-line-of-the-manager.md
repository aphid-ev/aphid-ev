---
id: mtyu.47
title: Measure a parameter and restore the defaults from the command line of the manager
status: open
priority: P2
created: "2027-01-02T13:16:10.649972599Z"
updated: "2027-01-02T13:16:10.649972599Z"
tags:
  - manager
depends_on:
  - mtyu.up
---

## Summary
`parameters restore` tells the user to measure the rest position of the pedal again, and the command line has no command for that. `Client::measure` and `Client::restore_defaults` exist in the core. The window gets a button for both in `mtyu.z5`, and the epic wants the command line to do everything that the window does.

## Component
`apps/manager-cli`, the `manager` wiki page.

## Acceptance criteria
- [ ] `parameters measure` asks first, and shows the value that the ECU measured or why it refused.
- [ ] `parameters defaults` asks first, and says that the defaults are not saved.
- [ ] Both have tests with `--simulate`.

## Verification
`just host ci`, `just site build`.