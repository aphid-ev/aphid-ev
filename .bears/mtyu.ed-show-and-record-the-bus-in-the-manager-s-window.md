---
id: mtyu.ed
title: Show and record the bus in the manager's window
status: done
priority: P2
created: "2027-01-01T16:41:30.822194284Z"
updated: "2027-01-02T15:23:48.192297915Z"
tags:
  - manager
depends_on:
  - mtyu.sz
  - mtyu.d6
attempts: 1
---

## Summary
A page with every message on the bus, to see what is there and what is missing.

## Component
`apps/manager`.

## Acceptance criteria
- [x] The list from `mtyu.sz`, one row for each identifier, which stays in its place while the values change. It can be filtered by name, sender and identifier.
- [x] A selected message shows its decoded fields and its bytes.
- [x] A message that has stopped is marked with the time since the last one.
- [x] Buttons to start and stop a recording, which show the file and the number of frames.
- [x] The page only listens. There is no way to send a frame from it.
- [x] It stays usable on a full bus, about 4000 frames per second.
- [x] Headless tests with the simulated car and with a log.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.

## Verification
`just host ci`, and a look at the page with the simulated car.
