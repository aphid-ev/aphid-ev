---
id: mtyu.u3
title: Replay a recorded bus log in the manager
status: done
priority: P1
created: "2027-01-01T16:41:30.628293807Z"
updated: "2027-01-02T09:50:07.975445247Z"
tags:
  - manager
depends_on:
  - mtyu.zy
attempts: 1
---

## Summary
The manager can take a log from `can-usb` or `candump -L` in place of the interface, to look at a drive afterwards and to develop against recorded data.

## Component
`apps/manager-core`.

## Acceptance criteria
- [x] A session from a log file gives its frames to the listeners at the pace of the recording, or as fast as they can take them.
- [x] It can only be listened to. A request or an update is refused with an error that says why.
- [x] The end of the log ends the session with that as the reason.
- [x] A line that does not decode is counted and skipped.
- [x] Host tests with a small log in the repository: both paces, a bad line, a request and the end.

## Implementation notes
- `can_usb_host::log::LogReader` reads the format.

## Verification
`just host ci`.
