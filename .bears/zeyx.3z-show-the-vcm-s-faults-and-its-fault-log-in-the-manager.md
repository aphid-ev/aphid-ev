---
id: zeyx.3z
title: Show the VCM's faults and its fault log in the manager
status: open
priority: P2
created: "2026-12-31T13:12:02.990725729Z"
updated: "2026-12-31T13:12:02.990725729Z"
tags:
  - manager
depends_on:
  - 6y59.8u
  - 6y59.44
  - mtyu.49
---

## Summary
The manager shows the faults that the VCM has latched now, and the log of earlier ones from its FRAM. For each it shows the name, the description and the probable causes. The user asked for this on 2026-12-31.

## Component
`apps/manager`, core library, command line and window.

## Acceptance criteria
- [ ] The latched faults come from the broadcast message, with name, detail, description, probable causes and how serious they are.
- [ ] A VCM that does not send is shown as such, and not as a VCM without faults.
- [ ] The log shows the newest entry first, with the number of the wake, the time since the wake, the odometer, the speed and the fault.
- [ ] The log can be saved to a file, and cleared after a question.
- [ ] A code that the manager does not know is shown with its number and its seriousness.
- [ ] Host tests against the fake bus: no fault, several faults, an empty log, a full log, a damaged entry, a refused clear and no answer.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- The texts come from the shared definitions of `6y59.8u` and are not repeated here.
- `mtyu.49` has the core that finds the ECUs and reads their parameters.

## Verification
`just host ci`.