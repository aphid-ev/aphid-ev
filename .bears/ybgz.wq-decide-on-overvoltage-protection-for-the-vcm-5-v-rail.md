---
id: ybgz.wq
title: Decide on overvoltage protection for the VCM 5 V rail
status: done
priority: P2
created: "2026-12-12T00:48:12.762263799Z"
updated: "2026-12-20T10:21:29.266470301Z"
tags:
  - manual
  - vcm
  - hw
  - safety
---

## Context
Both MCUs take their 3.3 V from one LMR51610 through a TLV75533 each. If the buck converter's high-side switch fails short, the protected 12 V supply reaches both TLV75533 inputs. That one fault can stop the main MCU and the monitor MCU together. The `vcm-electrical` page argues that a fault in one 3.3 V supply does not stop the other MCU, and does not cover this fault.

Found while drawing the power sheet on 2026-12-12. The user has not decided.

## Steps
- Check the absolute maximum input voltage of the TLV75533 in its datasheet.
- Decide between accepting the fault and adding overvoltage protection on the 5 V rail.
- Check what SAFE PWR does when both MCUs lose their supply. The pull-down on the switch input should keep it off.
- Write the decision and its reason on the `vcm-electrical` wiki page.
- If protection is added, draw it on the power sheet.

## Expected result
The `vcm-electrical` page says what happens when the buck converter fails short, and the schematic matches it.