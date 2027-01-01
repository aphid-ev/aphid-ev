---
id: 2h7v
title: "M9: Finalize the BMS firmware"
type: epic
status: open
priority: P1
created: "2026-11-22T10:52:23.602228555Z"
updated: "2026-11-22T10:52:23.602228555Z"
tags:
  - bms
  - crates
  - safety
depends_on:
  - 6duk
  - thmn
---

## Goal
Master firmware that measures every cell, enforces the pack limits, drives its contactors as the VCM commands and reports to the VCM.

## Scope
- Behaviour in a `crates/` BMS library with host tests: cell and temperature limits, state of charge, the current-limit calculation, balancing decisions, and the rules for when the contactors follow the VCM.
- `ecus/bms/firmware`: isoSPI driver for the slave front ends, shunt ADC, contactor drivers and Aphid-CAN messages from M1. Creating it also stops `just bms ci-firmware` falling back to the host workspace.
- Linked behind the bootloader from M3.

## Decisions
- The BMS sleeps by the rule on the `aphid-can` wiki page, with the type from `c89b.48`. The other BMS does not keep it awake.
- The first valid fast status is on Aphid-CAN within 500 ms of the first contactor command, from sleep. If traffic arrives while the BMS goes to sleep and its supply stays on, it makes a new application without a reset, because a reset has the bootloader's wait.
- The BMS never resets on a request over CAN while a contactor is closed (`thmn.89`). The user decided this on 2026-12-22.
- A broken `V_out` lead is detected while the pack is closed and stored in the FRAM, as under "Broken `V_out` lead" on the `contactors` wiki page. The VCM's fault clear bit does not clear it. The user chose this on 2026-12-23.
- The BMS reads the auxiliary contacts with a pulse at start and 40 ms after each change of a main output, and reports `contact_mismatch`, as under "Auxiliary contacts" on the `contactors` wiki page. It reports a mismatch until the first reading. A parameter turns the check off for contactors without the contact. The user decided this on 2026-12-23.
- One firmware runs on both masters; front or rear is a parameter or node ID from M1.
- The state of charge, the current limits and the balancing follow "State of charge", "Current limits" and "Balancing" on the `bms` wiki page. The user decided on 2026-12-28:
  - Each BMS runs its own Kalman filter for its cells. The VCM takes the lower state of charge and the lower limits.
  - The BMS samples the current at about 1 kHz and counts the charge. The filter uses that sum and runs at a slower rate.
  - The estimator may use `f32`. Protection and limits stay in integers.
  - The BMS stores the state of charge and its uncertainty in the FRAM and blends in the cell voltages at start.
  - The VCM leads the balancing while the charge cable is connected. A BMS does not stay awake to balance.
  - The open request on the string current has a margin of 10 % plus 5 A.
- The wiki pages were extended on 2026-12-29, after a review by the user. The user decided then:
  - The charge voltage is not sent to the BMS. A charge to less than 4.10 V stops when the highest cell reaches the voltage. This can be improved later if it is needed.
  - `R` has higher values for cold cells until a module has been measured.
  - Balancing runs for at most 10 hours after a charge. The 12 V load is measured in the finished car, in `pcez.47`.
- Each pack has its own shunt, and each BMS uses only its own measurements. The user decided this on 2026-12-29, because the current over Aphid-CAN made the firmware more complex and a second shunt costs little. It replaced the string charge message. See `2h7v.z7`.
- The VCM runs the whole contactor sequence, precharge included. The user confirmed this on 2026-12-29. The front BMS only refuses to close its pack when it has not been precharged.
- A BMS starts blocked after every wake and reset, as under "BMS rules" on the `contactors` wiki page.
- The figures marked as proposals on the `bms` page are start values. The user accepted them on 2026-12-28. The measurement in `2h7v.gd` and the cell datasheet confirm or replace them.
- All of this code runs on the host on simulated data and on recorded data, locally and as tests in CI. The user asked for this on 2026-12-28. The simulation is `2h7v.nc`.

## Safety
Every limit and the contactor fault reactions follow M1. Each is covered by a host test.

## Acceptance
- [ ] `just bms ci-firmware` and `just host ci` pass.

## Verified on hardware
On one module, then one pack with current limited: limits trip and open the contactor at the specified values, and the front BMS refuses to close without precharge.