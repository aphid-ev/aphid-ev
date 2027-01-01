---
id: zeyx.ju
title: Show the live values of the VCM in the manager
status: open
priority: P2
created: "2026-12-31T23:45:00.430402561Z"
updated: "2026-12-31T23:45:00.430402561Z"
tags:
  - manager
depends_on:
  - mtyu.49
---

## Summary
A page in the manager with the state of the VCM as it is now: the analog and digital inputs, the outputs, the speed, the torque request and the operating state. It is used at the bench, and in the passenger seat while someone else drives and the parameters are tuned. The user asked for this on 2027-01-01.

## Component
`apps/manager`, core library and window.

## Acceptance criteria
- [ ] The page shows every value of the VCM's live data messages with its name and unit.
- [ ] A value that the VCM sends as unknown is shown as unknown. A value whose message has stopped is shown as old, and not as the last value.
- [ ] The speed, the pedal position and the torque request are also drawn over the last seconds.
- [ ] The latched faults from `zeyx.3z` are visible on the page.
- [ ] The page only listens. It sends nothing on the bus.
- [ ] Host tests against the fake bus: normal data, an unknown value, a message that stops, and no VCM.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- A change of a torque parameter goes to the VCM at once, and saving is a separate step. The user decided this on 2027-01-01.
- The parameters of the torque should be reachable without leaving the page, so that a change and its effect are seen together. They can be written while the car drives.

## Verification
`just host ci`.

## Not verifiable here
A real car.