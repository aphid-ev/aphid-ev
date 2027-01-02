---
id: mtyu.n8
title: Mark the parameters that do not have their default value
status: open
priority: P2
created: "2027-01-02T15:10:14.885200560Z"
updated: "2027-01-02T15:10:14.885200560Z"
tags:
  - manager
depends_on:
  - mtyu.z5
---

## Summary
The parameter list should show at a glance which values differ from their defaults. The user asked for it on 2027-01-02, as a later task.

## Component
`apps/manager-core`, `apps/manager`, the `manager` wiki page.

## Acceptance criteria
- [ ] A row whose value in use is not the default has a mark, which is not only a colour.
- [ ] The mark cannot be confused with the one for a change that is not saved. A value can have both.
- [ ] A value that the ECU measures or changes itself, such as the odometer, is not marked.
- [ ] The list can be limited to the marked parameters.
- [ ] Headless tests with the simulated car.

## Implementation notes
- The page has both values already: `Row::value` and `parameter.range.default()`. Each row also shows the default as text.
- Whether a measured calibration value, such as the rest position of the pedal, should have a mark is open. It is never at its default in a calibrated car. Ask the user before the work starts.

## Verification
`just host ci`, `just site build`, and a look at the page with the simulated car.