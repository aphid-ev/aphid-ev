---
id: m9a5
title: "M12: Add charging"
type: epic
status: open
priority: P2
created: "2026-11-22T10:52:44.792643891Z"
updated: "2026-11-22T10:52:44.792643891Z"
tags:
  - vcm
  - bms
  - crates
  - safety
depends_on:
  - qg2z
---

## Goal
The car charges from AC through the Mitsubishi Outlander OBC, with the BMS limiting current to what the cells accept, and runs its 12 V DC/DC whenever it is on.

## Scope
- The OBC and DC/DC messages on EV-CAN in `crates/ev-can`.
- Charge control in the VCM: starting the charge on the proximity pilot, the inlet lock and status LEDs, the request to the OBC, stopping on BMS limits or faults.
- Charge-current limits from the BMS over Aphid-CAN.
- Charge status in the manager.
- The `obc` and `ev-can` wiki pages.

## Decisions
- The OBC handles the control pilot and regulates charge current to what the charging point advertises. The VCM does not read CP.
- Per the `obc` page: a Type 2 inlet, single-phase at up to 16 A. The proximity pilot, the inlet lock and the status LEDs connect to the VCM.
- The end of the charge and the balancing follow "End of charge" and "Balancing" on the `bms` wiki page. The user decided on 2026-12-29:
  - The charge voltage is a parameter of the VCM only and is not sent to the BMS.
  - A charge that stays below 2 A for 30 minutes before it is complete ends. The LED is red and the cells are not balanced.
  - Balancing runs for at most 10 hours.
- The inlet lock follows the rules under "Lock" on the `obc` wiki page. The VCM requests charge current only while the feedback switch is closed, and unlocks only after the charge current has stopped, also while the cells balance.
- The stop button beside the inlet ends the charge and unlocks. The user decided on 2026-12-29 to keep it, because having to turn the key to stop a charge is awkward.
- Open: how the VCM knows that the current has stopped, and what it does when the lock does not reach its position.

## Safety
Charging stops and the contactors open on any BMS limit, lost CAN peer or interlock fault, as specified in M1.

## Acceptance
- [ ] Charge-control logic covered by host tests, including every stop condition.

## Verified on hardware
On the bench, then in the car: charge at a limited current, see it taper at the cell limit, and see it stop when the plug is pulled or a fault is injected.