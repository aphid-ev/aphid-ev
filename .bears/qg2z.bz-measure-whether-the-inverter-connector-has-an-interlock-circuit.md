---
id: qg2z.bz
title: Measure whether the inverter connector has an interlock circuit
status: open
priority: P2
created: "2026-11-23T18:12:37.812405Z"
updated: "2026-12-22T12:47:49.666698Z"
tags:
  - wiring
  - site
  - manual
  - safety
---

## Summary
The HV interlock loop leaves out the inverter. The 2013 Leaf service manual lists no interlock pins on its signal connector (TMS-25) and places the cover switch in the PDM (EVC-159), but the connector may have pins that the manual leaves out.

## Steps
- With the inverter disconnected and its capacitors discharged, note which cavities have a pin beyond 14, 15, 17 to 21, 27, 42 and 44 to 49.
- Measure continuity between the extra pins with the top cover on and off.

## Acceptance criteria
- [ ] The result is on the `inverter` page.
- [ ] If there is a circuit, both interlock ports are on the control connector in `wiring/components/hv/inverter.wb` with pin numbers and a source, the loop runs through them in `wiring/systems/safety.wb`, the leads appear in a harness view, and the `safety` and `rear-loom` pages say so.
- [ ] If there is none, the user has decided whether the cover gets its own switch.
- [ ] `just wiring check` passes and the site builds.
