---
id: mtyu.rs
title: Update the firmware of one ECU or the whole car in the manager's window
status: done
priority: P2
created: "2027-01-01T16:41:30.782607041Z"
updated: "2027-01-02T14:02:06.651657617Z"
tags:
  - manager
  - site
  - safety
depends_on:
  - mtyu.6p
  - mtyu.9u
attempts: 1
---

## Summary
The window runs the same updates as the command line, and shows what the user has to do at the car.

## Component
`apps/manager`, the `bootloader` and `manager` wiki pages.

## Acceptance criteria
- [x] One ECU can be updated from an image file or from the embedded firmware, and the whole car from the embedded firmware. A build without embedded firmware offers only the file.
- [x] Before it starts, the page shows the old and the new version and the steps from "Updating an ECU in the car" on the `bootloader` wiki page, and asks.
- [x] Progress for each ECU, with the same advice as the command line when an ECU does not answer.
- [x] A failure says which ECUs are updated and which are not, and can be continued from the page.
- [x] No other request is sent while an update runs, and the live pages keep listening.
- [x] An older image needs its own confirmation, and an image for another type of ECU is refused.
- [x] Headless tests with the simulated car: one ECU, the whole car, an interruption followed by a second run, and an ECU that refuses to reset.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- The procedure stays in `manager-core`. Texts that both programs show, such as `rescue` in the command line, move there.

## Safety
The update stays resumable and skips no verification.

## Verification
`just host ci`, `just site build`, and a look at the page with the simulated car.

## Not verifiable here
A real update, see `mtyu.q7`.
