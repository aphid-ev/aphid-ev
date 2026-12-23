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
Master firmware that measures every cell, enforces the pack limits, controls its contactor (and precharge on the front BMS) and reports to the VCM.

## Scope
- Behaviour in a `crates/` BMS library with host tests: cell and temperature limits, state of charge, the current-limit calculation, balancing decisions, and the front BMS's precharge sequence.
- `ecus/bms/firmware`: isoSPI driver for the slave front ends, shunt ADC, contactor drivers and CAN2 messages from M1. Creating it also stops `just bms ci-firmware` falling back to the host workspace.
- Linked behind the bootloader from M3.

## Decisions
- The BMS sleeps by the rule on the `ev-can` wiki page, with the type from `c89b.48`. The other BMS does not keep it awake, and it sends nothing while it stays awake to balance.
- The first valid fast status is on CAN2 within 500 ms of the first contactor command, from sleep. If traffic arrives while the BMS goes to sleep and its supply stays on, it makes a new application without a reset, because a reset has the bootloader's wait.
- The BMS never resets on a request over CAN while a contactor is closed (`thmn.89`). The user decided this on 2026-12-22.
- A broken `V_out` lead is detected while the pack is closed and stored in the FRAM, as under "Broken `V_out` lead" on the `contactors` wiki page. The VCM's fault clear bit does not clear it. The user chose this on 2026-12-23.
- The BMS reads the auxiliary contacts with a pulse at start and 40 ms after each change of a main output, and reports `contact_mismatch`, as under "Auxiliary contacts" on the `contactors` wiki page. It reports a mismatch until the first reading. A parameter turns the check off for contactors without the contact. The user decided this on 2026-12-23.
- One firmware runs on both masters; front or rear is a parameter or node ID from M1.

## Safety
Every limit, the precharge timing and the contactor fault reactions follow M1. Each is covered by a host test.

## Acceptance
- [ ] `just bms ci-firmware` and `just host ci` pass.

## Verified on hardware
On one module, then one pack with current limited: limits trip and open the contactor at the specified values, and precharge completes or aborts as specified.