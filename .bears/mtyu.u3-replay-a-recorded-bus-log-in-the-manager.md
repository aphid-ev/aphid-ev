---
id: mtyu.u3
title: Replay a recorded bus log in the manager
status: open
priority: P1
created: "2027-01-01T16:41:30.628293807Z"
updated: "2027-01-01T16:42:01.598723662Z"
tags:
  - manager
depends_on:
  - mtyu.zy
---

## Summary
The manager can take a log from `can-usb` or `candump -L` in place of the interface, to look at a drive afterwards and to develop against recorded data.

## Component
`apps/manager-core`.

## Acceptance criteria
- [ ] A session from a log file gives its frames to the listeners at the pace of the recording, or as fast as they can take them.
- [ ] It can only be listened to. A request or an update is refused with an error that says why.
- [ ] The end of the log ends the session with that as the reason.
- [ ] A line that does not decode is counted and skipped.
- [ ] Host tests with a small log in the repository: both paces, a bad line, a request and the end.

## Implementation notes
- `can_usb_host::log::LogReader` reads the format.

## Verification
`just host ci`.
