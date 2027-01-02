---
id: mtyu.9u
title: Update every ECU in the car with one command from the manager
status: done
priority: P2
created: "2026-12-30T11:30:07.077125431Z"
updated: "2027-01-02T13:45:28.835985561Z"
tags:
  - manager
  - safety
depends_on:
  - mtyu.45
  - mtyu.up
  - mtyu.j2
  - thmn.89
attempts: 1
---

## Summary
`manager-cli update` compares the ECUs in the car with the embedded images and updates the ones that differ, after the user says yes. An update is offered and never forced. The user agreed on 2026-12-30.

## Component
`apps/manager-core` and `apps/manager-cli`, the `bootloader` wiki page.

## Acceptance criteria
- [x] Shows each ECU with its version and the embedded one, and asks before it changes anything. The user can choose single ECUs.
- [x] Saves the parameters of each ECU to a file first. An ECU in its bootloader cannot give them, which the command says.
- [x] Updates the VCM supervisor first, because its frames go through the main MCU. The VCM main MCU comes after it, then the BMS controllers and the display.
- [x] After each update it reads the version back, and it lists the parameters that are new and have their default.
- [x] Stops at the first failure and says which ECUs are updated and which are not. Running it again continues with the rest.
- [x] An older image than the one in the ECU needs its own confirmation, which `--yes` does not give. The text says that a parameter only the newer firmware has is lost at the next save.
- [x] When a node does not reset, the message says that the car has to be out of Ready with the contactors open.
- [x] Host tests against the fake bus: all updated, nothing to do, an interruption at each ECU followed by a second run, and a node that refuses.

## Implementation notes
- The supervisor's version comes from `6y59.gs`. When it is unknown, offer the update.
- Tell the user to connect the computer to a charger, and to keep the 12 V battery charged.

## Verification
`just host ci`, `just site build`.