---
id: mtyu.n8
title: Mark the parameters that do not have their default value
status: done
priority: P2
created: "2027-01-02T15:10:14.885200560Z"
updated: "2027-01-02T15:33:49.130277490Z"
tags:
  - manager
depends_on:
  - mtyu.z5
attempts: 1
---

## Summary
The parameter list should show at a glance which values differ from their defaults. The user asked for it on 2027-01-02, as a later task.

## Component
`apps/manager-core`, `apps/manager`, the `manager` wiki page.

## Acceptance criteria
- [x] A row whose value in use is not the default has a mark, which is not only a colour.
- [x] The mark cannot be confused with the one for a change that is not saved. A value can have both.
- [x] A measured calibration value is marked too. A value that the ECU changes itself, such as the odometer, is not.
- [x] The mark is small. It is a button that restores the default without saving it. A measured value has the mark without the button.
- [x] The list can be limited to the marked parameters.
- [x] Headless tests with the simulated car.

## Implementation notes
- The page has both values already: `Row::value` and `parameter.range.default()`. Each row also shows the default as text.
- The user decided on 2027-01-02 that measured calibration values are marked like the others, and that only they have no restore button.
- The full position of the pedal is typed in, but it is also measured in each car, so it has no button either.

## Verification
`just host ci`, `just site build`, and a look at the page with the simulated car.