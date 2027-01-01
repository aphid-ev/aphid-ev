---
id: 6y59
title: "M6: Finalize the VCM firmware"
type: epic
status: open
priority: P1
created: "2026-11-22T10:52:02.970861196Z"
updated: "2026-11-22T10:52:02.970861196Z"
tags:
  - vcm
  - crates
  - safety
depends_on:
  - 6duk
  - thmn
---

## Goal
Main and supervisor firmware that drive the car: torque from the pedal, direction, contactor authorization, cooling and lights, with the supervisor checking the main MCU.

## Scope
- Behaviour in `crates/vcm-control` (main), `crates/vcm-supervision` (supervisor), `crates/vcm-common` (both) and `crates/ev-can`, with host tests; `ecus/vcm/firmware/{main,supervisor}` wire it to the peripherals.
- `crates/ecu-core` and `ecus/common`, which the BMS firmware (M9) also uses.
- Main: throttle, direction, torque requests on EV-CAN, inverter status, Aphid-CAN messages and parameters from M1, high-side outputs.
- Supervisor: throttle plausibility, torque cross-check, main/supervisor heartbeat, interlock and the contactor supply.
- Linked behind the bootloader from M3.

Charging is M12. Configuration pages are M7.

## Decisions
- Each fault has a fixed code, a name, a description and probable causes in one shared place. The VCM sends its latched faults on Aphid-CAN, and the display and the manager show them (`6y59.8u`). The user decided this on 2026-12-31.
- The VCM keeps the odometer (`6y59.gn`) and one log of the faults for the whole car (`6y59.44`) in its FRAM. The BMS controllers have no log. The user decided this on 2026-12-31.
- No version of the serial link may lock the VCM out of an update. The main MCU can be updated without the supervisor, and the supervisor with only a working main MCU (2026-12-30).
- The VCM main MCU forwards the inverter's diagnostics and the updates of the supervisor between Aphid-CAN and EV-CAN, and nothing else, only in the service mode with the contactors open (`6y59.2t`). The user decided this on 2026-12-30.
- The VCM never resets on a request over CAN in ready or active mode (`thmn.89`). The user decided this on 2026-12-22.
- The structure on the `firmware` wiki page: one step function per MCU, time and inputs as arguments, complete outputs on every step. `vcm-control` and `vcm-supervision` never depend on each other.
- The supervisor has no parameters and stores nothing in flash. Its limits are constants, specified on the `supervisor-firmware` wiki page under "Fixed limits". It does not compare the size of the torque with the pedal position; it checks limits that hold for any torque map.
- The main application calibrates the pedal and refuses a calibration that the supervisor's fixed limits do not allow. A host test checks that no accepted calibration makes the supervisor trip.
- The serial link carries cyclic postcard messages with a sequence number and an echo, framed with COBS and a CRC. No requests and replies.
- The prototype code in `crates/vcm-core` is kept only where a task says so. `link.rs` is the starting point for the link; the two pedal checks, the direction controller and the supervisor checks are rewritten from the wiki.
- Starts on Nucleo boards before revision A exists, since the logic is host-tested. Pin mapping follows the schematic once M5 fixes it; a firmware states which board revisions it supports.

## Safety
Torque, direction, contactor authorization and every fault reaction follow the behaviour written in M1. Each is covered by a host test.

## Acceptance
- [ ] `just vcm ci-firmware` and `just host ci` pass.
- [ ] No panicking paths while driving.

## Verified on hardware
On revision A with the inverter on the bench at low voltage: pedal to torque request, direction changes only as specified, and the supervisor opening the contactor supply on each injected fault.