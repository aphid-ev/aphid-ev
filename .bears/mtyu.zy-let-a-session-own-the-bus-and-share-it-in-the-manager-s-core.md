---
id: mtyu.zy
title: Let a session own the bus and share it in the manager's core
status: done
priority: P1
created: "2027-01-01T16:41:30.589919415Z"
updated: "2027-01-02T00:01:17.458192213Z"
tags:
  - manager
depends_on:
  - mtyu.uh
attempts: 1
---

## Summary
`update` takes the bus for itself, so nothing else can listen while it runs. The window has to show live data, read parameters and follow an update at the same time. A session owns the interface, gives every received event to all who listen, and lets one at a time send requests.

## Component
`apps/manager-core`.

## Acceptance criteria
- [x] A session runs on a thread of its own with a tokio runtime, so a program with another executor, such as GPUI, can use it through a handle.
- [x] Several listeners each get every frame with the time of the interface. They also get the changes of the bus state, the bus errors and the lost frames, which `UsbBus` drops today.
- [x] A listener that is too slow loses events, learns how many, and does not hold up the others.
- [x] One user at a time may send requests. Another one that tries gets told that the bus is busy, and with what.
- [x] `update` runs through the session while another listener keeps getting frames.
- [x] The session has a state that can be watched: connected, with the firmware version and serial number of the interface, or ended, with the reason. An unplugged interface ends it.
- [x] Disconnecting frees the interface, so that another program can open it.
- [x] An interface that is missing and one that another program uses give two different errors.
- [x] Nothing opens a real interface except an explicit call to connect.
- [x] Host tests against the fake bus for each of these, and the existing tests of `update` pass.

## Implementation notes
- A handle that implements `Bus` keeps `update` and the later parameter client as they are. `send` returns when the interface has taken the frame, because the timeouts in `update` count on it.
- `UsbCanDevice::receive_timed` gives the time as a `u64` that does not wrap.
- The speed of an update matters most for the display, whose firmware is large. Do not add a round trip between the threads for every frame of a block if it can be avoided.

## Edge cases
- A session that ends in the middle of an update.
- A bus without another node, where sending waits for ever.
- Disconnect while a request waits for its answer.

## Verification
`just host ci`.

## Not verifiable here
The speed over a real interface. `mtyu.q7` covers it.
