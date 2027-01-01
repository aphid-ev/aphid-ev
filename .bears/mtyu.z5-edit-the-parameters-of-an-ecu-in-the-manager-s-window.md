---
id: mtyu.z5
title: Edit the parameters of an ECU in the manager's window
status: open
priority: P2
created: "2027-01-01T16:41:30.762344685Z"
updated: "2027-01-01T16:41:30.762344685Z"
tags:
  - manager
depends_on:
  - mtyu.d6
  - mtyu.49
  - mtyu.up
---

## Summary
One page for the parameters of any ECU, made from its shared table. An ECU that gets a table later needs no new page.

## Component
`apps/manager`.

## Acceptance criteria
- [ ] Every parameter with its name, value, unit, limits and default, and a field to search for a name.
- [ ] Values are shown and entered in the unit that is most convenient for the user, such as Nm, % and km/h. An entered value is rounded to the nearest one that the protocol can carry, and the page shows the value that is used.
- [ ] A value outside the limits cannot be sent. The ECU still decides, and its refusal is shown in words beside the parameter.
- [ ] A changed value goes to the ECU when the user confirms the field, and the page shows the value that the ECU answers with. Saving is a separate step, and the page shows that there are unsaved changes.
- [ ] A parameter that needs the safe state says so. One that can only be measured has a button for that and no field.
- [ ] A parameter that the ECU does not have is marked.
- [ ] Restoring the defaults asks first.
- [ ] Saving to a file and writing back use `mtyu.up`, and show the changes before they are written.
- [ ] Headless tests with the simulated car: a write, a refusal, a save, a lost answer and an ECU without a table.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- Several parameters that belong together, such as the torque map, get their own page in M7 when they need one.
- Another major version shows the plain list only, see `mtyu.45`.

## Verification
`just host ci`, and a look at the page with the simulated car.
