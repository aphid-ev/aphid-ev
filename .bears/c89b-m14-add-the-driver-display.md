---
id: c89b
title: "M14: Add the driver display"
type: epic
status: open
priority: P2
created: "2026-12-21T22:42:36.362573518Z"
updated: "2026-12-25T23:46:17.076650895Z"
tags:
  - crates
  - vcm
  - site
  - wiring
---

## Goal
A round display in the dash replaces the speedometer of the 1961 Beetle. It keeps the look of the original dial and shows speed, state of charge, the selected direction, a green READY and an odometer. While the car charges it shows the state of charge and the charging power.

## Scope
- A new ECU, `display`, on Aphid-CAN: board, firmware and logic crate.
- The Aphid-CAN messages it needs, sent by the VCM.
- Speed, distance and READY in `vcm-control`.
- A bootloader port for its MCU.
- The wiring of the display, and the wiki page.

Out of scope for now: warning lamps other than for the faults of the VCM, the high beam indicator, touch, dimming with the lights, and diagnostics pages.

## Decisions
Agreed with the user on 2026-12-21:
- Display: Waveshare 4-DSI-TOUCH-C. Round, 720x720, 2-lane DSI, JD9365 controller, 5 V.
- MCU: STM32U5G9 in LQFP. Its 3 MB of internal RAM holds two RGB565 frames, so the plan is a board without external memory. It is the one DIY ECU that is not an STM32G4, because no G4 has a DSI host.
- Since 2026-12-22: the display has an always-on 12 V supply and wakes on Aphid-CAN traffic, with the same circuit and the same sleep rule as the BMS controllers. The supply comes from an always-live circuit of the Beetle's own fuse box, through a separate fuse in the dash. This replaces IO 3 of the VCM, which is spare again.
- Only the VCM and the service tool keep a node awake. A node stops sending 1 s after their last message and sleeps after 5 s, as on the `aphid-can` wiki page.
- Since 2026-12-31: the VCM keeps the odometer in its FRAM and sends the full reading (`6y59.gn`). The display board has no FRAM. This replaces the decision to keep it in the display.
- Speed comes from the motor speed. The gearbox is locked in 2nd gear and there is no clutch, so the ratio is constant. The ratio is a calibration parameter of the VCM.
- With the key in RUN the VCM closes the contactors as soon as the checks pass and precharge is complete. Turning the key to START enters ready mode when the contactors are closed and no fault is latched. A turn to START before the contactors have closed is remembered until the key is turned off or a fault is latched. Ready mode is required to select D or R. READY shows it.
- While charging, the display shows the state of charge and the charging power.
- No warning lamps in the first version. Since 2026-12-31 the display does show the latched faults of the VCM, with what they mean for the driver (`c89b.uy`).
- Aphid-CAN runs VCM, rear BMS, front BMS, display. The VCM and the display have the terminations. Only the CAN pair runs from the front pack to the display, and the display adds no wires to the tunnel.
- The odometer reading can be written as a calibration parameter, since 2026-12-31 of the VCM.

Agreed with the user on 2026-12-26:
- The firmware comes first, on an STM32U5G9J-DK1, and the schematic waits. The order is: a test pattern on the kit's own 480x480 screen, the Waveshare panel through an adapter, the dial, Aphid-CAN, the decision on external memory (`c89b.sf`), and then the board.
- The firmware supports one board at a time: the kit first, then it is moved to the real board. No build works for both.
- The board stays as close to the kit as possible.

Agreed with the user on 2026-12-27:
- The dial is shown on the kit's own 480x480 screen first, and moves to the Waveshare panel when that works and the adapter is built. This replaces the decision of 2026-12-26 to use the kit's screen only for a test pattern.
- Two RGB565 frame buffers and 60 Hz. The GFXMMU is a possible later improvement (`c89b.3x`).
- The graphics are SVG files in the repository, rasterized to RGB565 when the crate is built. Claude makes a placeholder dial and needle, and the user draws the real ones in Inkscape.
- Text in an SVG is converted to paths before it is committed. The build refuses a file that still has text.
- The needle is one bitmap that is rotated when it is drawn, not one bitmap per angle.
- The firmware uses embassy from the branch `stm32u5-gfxmmu` of the user's fork, with the commit pinned in `Cargo.lock` (`c89b.e6`).
- CAN, FRAM and sleep are left out at first, but the firmware is built on the shared crates from the start.

Agreed with the user on 2026-12-28:
- The display shows the turn signals with one green double arrow, like the lamp in the original speedometer. The original harness drives it, so the display board gets an input for the lead to that lamp (`c89b.xv`, `c89b.sw`).

Chosen by Claude, for the user to correct:
- External RAM, if it is needed, is PSRAM on the HSPI or OCTOSPI, because the U5 has no controller for parallel SDRAM.
- The display grounds to the body at the dash, so it needs no ground lead through the tunnel.
- READY stays lit while driving.
- The message layouts in `crates/aphid-can`: `VehicleStatus` on 0x600 every 50 ms and `TripStatus` on 0x610 every 200 ms.
- The display sends only its bootloader's frames on Aphid-CAN. It has no parameters.
- An odometer write is refused while the car moves.
- The turn signal lamp follows its lead without blinking of its own, is shown also when Aphid-CAN is silent, and does not keep the display awake.
- The input for the lamp lead has the circuit of the VCM's switch inputs.

## Open questions
- Whether the lead of the turn signal lamp has 12 V while the lamp is lit, and is dead with the key off. `c89b.ag` measures it.
- Whether the board needs external flash or RAM. `c89b.sf` decides it.

## Safety
- Aphid-CAN carries the contactor commands, and a BMS opens its contactors after 100 ms without them. The display uses the lowest priorities on the bus, and a fault in it must not block the bus. Its CAN transceiver needs a dominant time-out.
- The display never shows an old value as if it were current. Without a valid `VehicleStatus` for 500 ms it blanks speed, state of charge, direction and READY.
- Nothing in the car depends on the display, and no message from it changes what the VCM does.

## Acceptance
- [ ] The display shows speed, state of charge, direction, READY and the odometer from Aphid-CAN messages.
- [ ] Unplugging Aphid-CAN blanks the values within 500 ms.
- [ ] The odometer survives a power loss at any moment.
- [ ] `just display ci`, `just host ci` and `just bootloader ci` pass.

## Verified on hardware
- The panel runs from an STM32U5G9, first on a development kit and then on the revision A board.
- The display wakes on Aphid-CAN traffic, and its sleep current is measured.
- With the display powered, unpowered, asleep and reset, the contactor traffic on Aphid-CAN shows no lost frames.
- The shown speed is compared with GPS.
