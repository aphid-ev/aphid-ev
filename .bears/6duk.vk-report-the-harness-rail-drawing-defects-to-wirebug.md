---
id: 6duk.vk
title: Report the harness rail drawing defects to wirebug
status: done
priority: P3
created: "2026-11-23T18:12:37.865440Z"
updated: "2026-12-22T15:28:08.394868692Z"
tags:
  - wiring
---

## Summary
Three things about harness views that are wirebug's to fix; the model does not work around them. Checked again on 2026-12-22 with v0.2.3, which changes nothing in the drawings since v0.2.1.

| Defect | Shows on | wirebug task |
| --- | --- | --- |
| A conductor between two connectors in the same column is hidden behind the boxes instead of reaching its pins | The stop-lamp rail in "Rear LV harness", the inlet ground rail and the CP lead in "Charge signal harness", the OBC ground lead in "Powertrain signal harness" | `ubt` |
| A wire label near the edge can be clipped by the canvas | No view at the moment: the labels just fit in the margin | `6uf` |
| A harness view cannot leave a cable or a wire out | "CAN harness" also carries the whole tunnel cable and the EV-signal lead | `hfg` |

The tasks are in `.bears/` of the wirebug repository. When a release fixes them, bump `wirebug_version`, re-render and look at these views.

## Acceptance criteria
- [x] The defects are tracked in the wirebug repository and linked here.