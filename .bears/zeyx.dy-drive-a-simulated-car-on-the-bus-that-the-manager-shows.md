---
id: zeyx.dy
title: Drive a simulated car on the bus that the manager shows
status: open
priority: P2
created: "2027-01-01T16:41:30.860936824Z"
updated: "2027-01-01T16:41:30.860936824Z"
tags:
  - manager
  - vcm
  - crates
  - site
depends_on:
  - mtyu.sh
---

## Summary
The simulated car of the manager gets the real applications, so that the pages for live data, faults and batteries can be built and tried without hardware. The simulation in `crates/vcm-control/tests/car` runs the VCM main application, the supervisor and the contactor logic of both BMS controllers, but it is test code that no other crate can use. The user agreed on 2027-01-01 that this comes with M7.

## Component
A new crate in `tools/`, `crates/vcm-control/tests/car`, `apps/manager-core`, the `firmware` wiki page.

## Acceptance criteria
- [ ] The simulated car is a library in `tools/`, as `battery-sim` is. The tests of `vcm-control` use it and test the same as before.
- [ ] The manager's simulated session can run that car in real time. Its frames on Aphid-CAN come from the applications themselves, and parameter requests go to them.
- [ ] The key, the gear lever, the pedals and a few faults can be set while it runs.
- [ ] The packs give cell voltages and temperatures. Use `battery-sim` for them if the two simulations fit together, and say so in the task if they do not.
- [ ] A changed torque parameter changes the simulated torque.
- [ ] Host tests for a drive that is started, a fault that shows on the bus, and a parameter that is written while driving.

## Implementation notes
- A crate in `tools/` may depend on both `vcm-control` and `vcm-supervision`. Neither of them may depend on the other outside their tests, see the `firmware` wiki page.
- A dev-dependency from `vcm-control` on a crate that depends on `vcm-control` works for tests in `tests/`, but not for unit tests inside the crate.

## Verification
`just host ci`, `just vcm ci-firmware`, `just site build`.
