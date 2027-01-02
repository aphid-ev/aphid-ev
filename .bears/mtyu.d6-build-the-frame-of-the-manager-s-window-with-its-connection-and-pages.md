---
id: mtyu.d6
title: Build the frame of the manager's window with its connection and pages
status: done
priority: P1
created: "2027-01-01T16:41:30.723812554Z"
updated: "2027-01-02T10:18:17.713727651Z"
tags:
  - manager
depends_on:
  - mtyu.sh
  - mtyu.u3
  - mtyu.xe
  - mtyu.uj
attempts: 1
---

## Summary
The window that every page lives in: connecting and disconnecting, the state of the bus, and the navigation from the approved design.

## Component
`apps/manager`, the `manager` wiki page.

## Acceptance criteria
- [x] The window starts without a connection. The user chooses the interface, the simulated car or a log file, and connects. Nothing opens the interface by itself.
- [x] A Disconnect button frees the interface, so that the command line can use it.
- [x] The state of the connection and the bus is always visible: not connected, connected, bus errors, bus-off, unplugged. An interface that is missing and one that is in use give different messages.
- [x] A simulated car and a replayed log are marked on every page as the design says.
- [x] A page is added in one place, with its name, its icon and the ECU it belongs to. M7 and M10 add theirs this way.
- [x] Received frames change the state at once, but the window draws at most once per frame of the screen.
- [x] Closing the window or disconnecting during a firmware update asks first.
- [x] The window has the dark theme of the design, whatever the system uses. The colours are in one place, so that a light theme can be added later.
- [x] Tests on GPUI's headless platform: connect to the simulated car, disconnect, and an interface that goes away.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- The session of `mtyu.zy` runs on its own thread. Logic that is not about drawing belongs in `manager-core`.

## Verification
`just host ci`, and a look at the window with the simulated car.
