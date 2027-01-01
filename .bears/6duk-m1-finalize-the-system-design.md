---
id: 6duk
title: "M1: Finalize the system design"
type: epic
status: open
priority: P0
created: "2026-11-22T10:51:28.180205011Z"
updated: "2026-11-22T10:51:28.180205011Z"
tags:
  - wiring
  - crates
  - site
  - safety
---

## Goal
Everything the ECUs and the app are built against is decided and written down: what each ECU connects to, what it says on Aphid-CAN, what can be configured, and how the HV contactors are sequenced and shut down.

## Scope
- The harness in `wiring/`: every signal, connector and pin per ECU, so the VCM and BMS boards have a fixed pinout to design to.
- The Aphid-CAN message set between the VCM and the BMS controllers, as a shared crate with host tests.
- The parameter model and the protocol for reading and writing parameters over CAN, as a shared crate.
- Node IDs for every ECU on Aphid-CAN, which the bootloader needs.
- The contactor and precharge sequence across the VCM supervisor and both BMS controllers, and the fault reactions, on the `contactors` and `safety` wiki pages.
- The MCU for each board, and whether the supervisor uses a different family on purpose.

Out of scope: board layout and firmware behaviour.

## Decisions
- The direction shifter is wired to the VCM. There is no direction controller ECU.
- EV-CAN is the OEM powertrain bus and Aphid-CAN the DIY bus, as on the `ev-can` and `aphid-can` pages.
- Aphid-CAN runs classic CAN at 500 kbit/s with standard 11-bit identifiers.
- STM32G491 with 512 KB for the VCM main MCU and the BMS masters, STM32G431 for the VCM supervisor and the dongle. The supervisor is a separate chip.

## Open questions
- None about the MCUs: STM32G491 with 512 KB for the VCM main and the BMS masters, STM32G431 for the VCM supervisor and the dongle, the supervisor as a separate chip (`6duk.th`).

## Safety
The contactor sequence, precharge timing and limits, and the reaction to every fault (lost Aphid-CAN peer, interlock open, supervisor disagreement, cell limit) are written by the user. Implementers follow them; they do not choose them.

## Acceptance
- [ ] `just wiring check` passes with every ECU's connectors modelled.
- [ ] Aphid-CAN messages and parameters are defined in `crates/`, with host tests.
- [ ] The contactor sequence and fault reactions are on the wiki.
- [ ] Each board's MCU is recorded on its wiki page.

## Verified on hardware
Nothing. This is design work.