---
id: zeyx
title: "M7: Add VCM configuration and diagnostics to the manager"
type: epic
status: open
priority: P2
created: "2026-11-22T10:52:13.855986953Z"
updated: "2026-11-22T10:52:13.855986953Z"
tags:
  - manager
  - vcm
depends_on:
  - mtyu
  - 6y59
---

## Goal
From the manager, the user can read and change the VCM's parameters (pedal calibration, torque maps, limits), watch live data and read fault codes.

## Scope
- A VCM page in the manager, using the parameter protocol from M1.
- Live data from EV-CAN and Aphid-CAN, fault codes and a bus log you can save.
- Pedal calibration as a guided procedure.
- The resolver offset of the inverter, since the motor and the inverter come from different cars.

## Decisions
- The manager reads and writes the resolver offset of the inverter through the VCM, which forwards only the inverter's diagnostic frames and only with the contactors open (`6y59.2t`). The user decided this on 2026-12-30.
- The service tool shows the loads of the high-side outputs, and which are overloaded, from `vcm_common::high_side`. An overload gives no warning and no reaction while driving, because the chip protects itself. The user decided this on 2026-12-30. The supervisor has the load of SAFE PWR in `vcm_supervisor::Outputs`, but the serial link does not carry it to the main MCU yet.

## Safety
Parameters that bound torque or limits are validated in the VCM against fixed bounds, not only in the app. They can be changed while driving, so that a passenger can tune the car. Only the pedal calibration and the restore of the defaults need open contactors, and the VCM refuses them otherwise. The user decided this on 2027-01-01.

## Acceptance
- [ ] Core logic tested against the fake bus in `just host ci`.

## Verified on hardware
- Calibrate the pedal on the bench and see the new range take effect after a restart.