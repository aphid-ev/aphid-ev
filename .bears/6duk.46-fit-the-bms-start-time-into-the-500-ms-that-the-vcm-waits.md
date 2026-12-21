---
id: 6duk.46
title: Fit the BMS start time into the 500 ms that the VCM waits
status: proposed
priority: P1
created: "2026-12-21T23:13:34.289035652Z"
updated: "2026-12-21T23:13:34.299839107Z"
tags:
  - crates
  - safety
---

## Summary
The `contactors` wiki page gives both BMS controllers 500 ms after the VCM starts sending to report a valid fast status. The bootloader waits 500 ms for a catch before it starts the application, as on the `bootloader` page. A BMS that wakes from sleep therefore always misses the deadline, and the VCM goes to `Fault`.

## Options
- Give the BMS controllers more time after wake, such as 1.5 s. This delays the contactors.
- Shorten the wait in the bootloader when the image is valid. This makes a node harder to catch.
- Skip the wait after a power-on and keep it after a reset that the application asked for.

## Acceptance criteria
- [ ] The user has chosen, and both wiki pages agree.
