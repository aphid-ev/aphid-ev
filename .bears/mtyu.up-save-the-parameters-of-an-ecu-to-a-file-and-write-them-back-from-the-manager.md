---
id: mtyu.up
title: Save the parameters of an ECU to a file and write them back from the manager
status: done
priority: P2
created: "2026-12-30T11:29:48.606921514Z"
updated: "2027-01-02T13:16:10.625525645Z"
tags:
  - manager
depends_on:
  - mtyu.49
attempts: 1
---

## Summary
A replaced board or a damaged FRAM loses calibrations such as the pedal and the gain of the current shunts. The manager saves all parameters of an ECU to a file that a person can read, and can write them back. The update of the car saves them first.

## Component
`apps/manager-core` and `apps/manager-cli`.

## Acceptance criteria
- [x] A text file per ECU with its node, firmware version, fingerprint, the date, and the ID, name, unit and value of each parameter.
- [x] Writing back shows the changes first and asks. It goes by ID, reports each value that the ECU refuses, continues with the rest, and saves only when the user says so.
- [x] A live parameter, such as the odometer, is in the file but is not written back unless the user names it.
- [x] A parameter that can only be measured, such as the rest position of the pedal, is in the file but cannot be written back. The manager says that it has to be measured again.
- [x] A file from another type of ECU is refused. A file from the other BMS asks first, because the calibration belongs to one board.
- [x] Host tests against the fake bus, with a file from an older table.

## Verification
`just host ci`.