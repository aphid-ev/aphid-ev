---
id: ace3
title: Measure whether the inverter connector has an interlock circuit
status: open
priority: P2
created: "2026-12-22T17:35:30.221480806Z"
updated: "2026-12-22T17:35:30.221480806Z"
tags:
  - manual
  - wiring
  - safety
---

## Summary
The HV interlock loop leaves out the inverter. The 2013 Leaf service manual lists no interlock pins on its signal connector (TMS-25) and places the cover switch in the PDM (EVC-159), but the connector may have pins that the manual leaves out.

## Steps
- With the inverter disconnected and its capacitors discharged, note which cavities have a pin beyond 14, 15, 17 to 21, 27, 42 and 44 to 49.
- Measure continuity between the extra pins with the top cover on and off.

## Done when
- The result is on the `inverter` page.
- If there is a circuit, the loop runs through it in `wiring/systems/safety.wb`, and the `safety` and `rear-loom` pages say so. If not, decide whether the cover gets its own switch.