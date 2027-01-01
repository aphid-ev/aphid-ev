---
id: mtyu.xe
title: Design the pages of the manager's window with the user
status: open
priority: P1
created: "2027-01-01T16:41:30.665646390Z"
updated: "2027-01-01T16:41:30.665646390Z"
tags:
  - manager
  - site
---

## Summary
Mockups of the whole window before it is built, including the pages for the VCM and the batteries that come in M7 and M10, because they decide the navigation. The user makes the decisions. This task is done in a conversation with the user and not in an unattended run.

## Component
The `manager` wiki page, with pictures in `site/static/images/`.

## Acceptance criteria
- [ ] Mockups in the light and the dark theme of: the overview of the ECUs, a firmware update of one ECU and of the car, the parameters of an ECU, the bus, and not being connected.
- [ ] Simpler mockups of the live data and the faults of the VCM (`zeyx.ju`, `zeyx.3z`) and of both batteries with every cell (`vtzz.9u`).
- [ ] Decided: how to move between the pages, where the state of the connection is shown, and how a simulated car and a replayed log are told apart from the real car.
- [ ] Decided: how a parameter shows its unit, limits, default, a value that is not saved, a refusal, and that it can only be written in the safe state.
- [ ] Decided: what an unknown value, an old value, a fault and a running update look like. Colour is never the only sign.
- [ ] The user has approved the mockups, and the wiki page has them together with the decisions.

## Implementation notes
- The window is used on a laptop, at the bench and in the passenger seat while someone else drives. Live values and the controls used while driving have to be large.
- Use what gpui-kit has, such as its sidebar, tables, forms and dialogs, before drawing something of its own.
- The torque parameters have to be reachable beside the live data, see `zeyx.ju`.

## Verification
The user's approval, `just site build`.
