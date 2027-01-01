---
id: mtyu.xe
title: Design the pages of the manager's window with the user
status: done
priority: P1
created: "2027-01-01T16:41:30.665646390Z"
updated: "2027-01-01T19:58:02.812734972Z"
tags:
  - manager
  - site
attempts: 1
---

## Summary
Mockups of the whole window before it is built, including the pages for the VCM and the batteries that come in M7 and M10, because they decide the navigation. The user makes the decisions. This task is done in a conversation with the user and not in an unattended run.

## Component
The `manager` wiki page, with pictures in `site/static/images/`.

## Acceptance criteria
- [x] Mockups in the dark theme of: the overview of the ECUs, a firmware update of one ECU and of the car, the parameters of an ECU, the bus, and not being connected.
- [x] Simpler mockups of the live data and the faults of the VCM (`zeyx.ju`, `zeyx.3z`) and of both batteries with every cell (`vtzz.9u`).
- [x] Decided: how to move between the pages, where the state of the connection is shown, and how a simulated car and a replayed log are told apart from the real car.
- [x] Decided: how a parameter shows its unit, limits, default, a value that is not saved, a refusal, and that it can only be written in the safe state.
- [x] Decided: what an unknown value, an old value, a fault and a running update look like. Colour is never the only sign.
- [x] The user has approved the mockups, and the wiki page has them together with the decisions. The page says that they are a proposal, and that the window may deviate from them for a good reason.

## Implementation notes
- The mockups are on a Claude Design canvas that only the user can open: https://claude.ai/artifact/7AxR2vAYnhZMCCyxCfGtdB. The layout follows Granit, and the colours and fonts follow the site.
- The user approved the layout, the five areas (Car, Drive, Batteries, Faults, Bus), the handling of parameters and the look on 2027-01-01. The light theme is left out for now. The decisions are in the epic.
- The window is used on a laptop, at the bench and in the passenger seat while someone else drives. Live values and the controls used while driving have to be large.
- Use what gpui-kit has, such as its sidebar, tables, forms and dialogs, before drawing something of its own.
- The torque parameters have to be reachable beside the live data, see `zeyx.ju`.

## Verification
The user's approval, `just site build`.
