---
id: c89b
title: "M14: Add the driver display"
type: epic
status: open
priority: P2
created: "2026-12-21T22:42:36.362573518Z"
updated: "2026-12-21T22:42:36.362573518Z"
tags:
  - crates
  - vcm
  - site
  - wiring
---

## Goal
A round display in the dash replaces the speedometer of the 1961 Beetle. It keeps the look of the original dial and shows speed, state of charge, the selected direction, a green READY and an odometer. While the car charges it shows the state of charge and the charging power.

## Scope
- A new ECU, `display`, on CAN2: board, firmware and logic crate.
- The CAN2 messages it needs, sent by the VCM.
- Speed, distance and READY in `vcm-control`.
- A bootloader port for its MCU.
- The wiring of the display, and the wiki page.

Out of scope for now: warning lamps, turn signal and high beam indicators, touch, dimming with the lights, and diagnostics pages.

## Decisions
Agreed with the user on 2026-12-21:
- Display: Waveshare 4-DSI-TOUCH-C. Round, 720x720, 2-lane DSI, JD9365 controller, 5 V.
- MCU: STM32U5G9 in LQFP. Its 3 MB of internal RAM holds two RGB565 frames, so the board needs no SDRAM and no QSPI flash. It is the one DIY ECU that is not an STM32G4, because no G4 has a DSI host.
- Power comes from IO 3 of the VCM, not from the EV relay. The EV relay circuit shares a fuse with the inverter ignition and brake switch 2, and IO 3 stays on while the VCM reports a fault.
- The odometer is kept in the display unit, in FRAM.
- Speed comes from the motor speed. The gearbox is locked in 2nd gear and there is no clutch, so the ratio is constant. The ratio is a calibration parameter of the VCM.
- With the key in RUN the VCM closes the contactors as soon as the checks pass and precharge is complete. Turning the key to START then enters ready mode, if the contactors are closed and no fault is latched. Ready mode is required to select D or R. READY shows it.
- While charging, the display shows the state of charge and the charging power.
- No warning lamps in the first version.
- CAN2 runs VCM, rear BMS, front BMS, display. The VCM and the display have the terminations. The 12 V lead from IO 3 follows the tunnel loom to the front pack and joins CAN2 there, to keep the number of wires in the tunnel down.
- The odometer reading can be written as a calibration parameter of the display.

Chosen by Claude, for the user to correct:
- The display grounds to the body at the dash, so it needs no ground lead through the tunnel.
- READY stays lit while driving.
- The message layouts in `crates/can2`: `VehicleStatus` on 0x600 every 50 ms and `EnergyStatus` on 0x601 every 200 ms.
- The display sends only its bootloader's frames and the answers to parameter requests on CAN2.
- An odometer write is refused while the car moves.

## Open questions
- What a turn to START does while the contactors are still closing: the VCM remembers it, or the driver has to turn the key again.

## Safety
- CAN2 carries the contactor commands, and a BMS opens its contactors after 100 ms without them. The display uses the lowest priorities on the bus, and a fault in it must not block the bus. Its CAN transceiver needs a dominant time-out.
- The display never shows an old value as if it were current. Without a valid `VehicleStatus` for 500 ms it blanks speed, state of charge, direction and READY.
- Nothing in the car depends on the display, and no message from it changes what the VCM does.

## Acceptance
- [ ] The display shows speed, state of charge, direction, READY and the odometer from CAN2 messages.
- [ ] Unplugging CAN2 blanks the values within 500 ms.
- [ ] The odometer survives a power loss at any moment.
- [ ] `just display ci`, `just host ci` and `just bootloader ci` pass.

## Verified on hardware
- The panel runs from an STM32U5G9, first on a development kit and then on the revision A board.
- With the display powered, unpowered and reset, the contactor traffic on CAN2 shows no lost frames.
- The shown speed is compared with GPS.
