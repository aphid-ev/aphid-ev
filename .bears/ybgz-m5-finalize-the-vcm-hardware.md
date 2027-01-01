---
id: ybgz
title: "M5: Finalize the VCM hardware"
type: epic
status: open
priority: P1
created: "2026-11-22T10:51:52.612616651Z"
updated: "2026-12-11T18:51:31.582972509Z"
tags:
  - vcm
  - hw
  - safety
depends_on:
  - 6duk
---

## Goal
A VCM board that is designed, built and brought up, tagged `vcm-hw-revA`.

## Scope
- Schematic and layout in `ecus/vcm/hardware`, to the pinout and MCUs fixed in M1.
- Clean ERC and DRC under `just vcm ci-hardware`.
- Ordering, assembly and bring-up: supplies, both MCUs on the probe, EV-CAN and Aphid-CAN transceivers, inputs and high-side outputs.
- The `vcm` wiki page's hardware section kept true.

Mostly manual: KiCad work, ordering and bench checks are the user's.

## Decisions
- Enclosure: Cinch ModICE ME-MX with breather, 581-01-30-075, and the 40-position header 581-01-40-011, which takes two 20-way Molex MX-150 plugs. The 24-position header in the current schematic is too small.
- Pinout: the table under I/O on the `vcm` wiki page, generated from `wiring/components/lv/vcm.wb`. Plug A has the inputs and CAN, plug B the supply and outputs. B+ and GND take two pins each, because a header contact carries 10 A.
- On 2026-12-29 the user reduced the board to make the parts fit. It has no spare I/O. The charge stop button stays, so that a charge can be stopped without the key. The inlet lock stays, because SFRO's handbook for electric vehicles asks for IEC 61851, and clause 6.3.2.3 of IEC 61851-1:2017 asks for a means that prevents disconnection under load. EV CTRL and FAN CTRL are high-side outputs on the main MCU's VNQ7050AJ, so there is no low-side switch.
- The coolant pump is a plain 12 V Bosch PAD on the pump relay, so the board has no pump PWM output and no tacho input.
- Main MCU STM32G491RET6 (64 pins, 512 KB, the part of the BMS master), supervisor STM32G431CBT6 as a separate chip with its own regulator and clock, replacing the STM32F405RG and STM32F091CC in the current schematic.
- The circuits and the main parts are on the `vcm-electrical` wiki page: two VNQ7050AJ high-side switches, a DRV8876 for the inlet lock, three TJA1042T/3, an LMR51610 buck converter and a TPS7B4250-Q1 for the accelerator supply. The 12 V switch inputs go to the MCU pins through dividers, with no input chip.
- The debug connectors are STDC14 headers on the underside, for the user's ST-LINK/V3. The user solders them on development boards and removes them before a board goes into the enclosure.
- Every 12 V switch input except IGN and CRANK keeps its pull-down FET, so the inputs behave the same. The user decided this on 2026-12-29.
- The stop and reverse lamp outputs are designed for LED lamps.
- SAFE PWR shares a VNQ7050AJ with DCDC EN. Only the supervisor switches SAFE PWR and reads that chip's sense and fault pins.

## Safety
The supervisor MCU must be able to cut the contactor high-side supply on its own, whatever the main MCU does.

## Acceptance
- [ ] `just vcm ci-hardware` passes.
- [ ] Bring-up checklist completed on revision A.

## Verified on hardware
- Supply rails, both MCUs reachable with probe-rs, both CAN buses passing frames with the dongle, and the supervisor cutting the high-side output.