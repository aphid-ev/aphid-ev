---
id: ybgz.58
title: Lay out the VCM board
status: open
priority: P1
created: "2026-12-11T18:08:00.435955991Z"
updated: "2026-12-30T13:17:53.300303671Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - ybgz.9k
  - ybgz.5f
  - ybgz.ch
  - ybgz.qx
  - ybgz.8f
---

## Summary
The layout was started in commit 9deae55 on 2026-12-21. The header, both MCUs, the high-side switches, the lock bridge and most of the power parts have a place. The main MCU changes to a smaller package in the task that reduces the schematic, so it has to be placed again. The other parts are parked outside the outline.

"Placement" on the `vcm-electrical` wiki page has a suggestion for the rest. The drawing is `site/static/images/vcm_placement.svg` and stays on the page, so update it if the layout ends up different.

## Steps
- `aphid-vehicle-controller.kicad_pcb` is for the Cinch ModICE ME-MX enclosure, 581-01-30-075, and the 40-position header, 581-01-40-011.
- Take the outline, the header footprint and the keep-out areas from sheet 2 of Cinch drawing 581 01 40 011: a board of 85.1 mm by 107.75 mm, 1.57 mm thick, with 40 holes of 1.27 mm on a 3.5 mm pitch in two rows 4.0 mm apart.
- Mount components on the top side only, apart from the two debug headers. A trial import on 2026-12-20 showed that everything fits the outline, but tightly, so the board is planned as 6 layers. The parts have shrunk from 2,460 mm² of courtyard to about 1,950 mm² since then, so check whether 4 layers are enough before routing. See the layer plan below.
- Route to the shared rules in `aphid-vehicle-controller.kicad_dru`, a symlink to `ecus/jlcpcb-6layer.kicad_dru`. Change the shared file, not Board Setup.
- Keep the supervisor MCU's regulator, clock and CAN transceiver apart from the main MCU's, so one fault on the board cannot take out both.
- Size the copper from the two B+ pins to the high-side switches, and from the four GND pins, for the 10 A feed.
- Put both STDC14 debug footprints on the underside, with room for the plug of the ST-LINK/V3 cable.

## Layer plan
Agreed on 2026-12-20. No rail gets a whole layer.

| Layer | Use |
| --- | --- |
| L1 | Components, fan-out, short routes |
| L2 | Solid ground |
| L3 | Signal routing |
| L4 | Power, split into regions |
| L5 | Solid ground |
| L6 | Signal routing, and wide `+12V` pours for the output drivers |

- L4 is `+3V3_MAIN` by default, because about 25 clamp diodes and pull-ups across the board use that rail. The other rails are islands cut out of it.
- `+3V3_SPV` is one island under the G431. Besides the MCU, its regulator and the EV-CAN transceiver, only seven clamps use it: the three accelerator channels, the home switch, `BRAKE1`, `BRAKE2` and `INTLK`. Place those channels next to the supervisor.
- `+5V` is an island near the regulators and the CAN transceivers.
- `+12V` is an island from the reverse-polarity FET to the VNQ7050s and the DRV8876. Pours on L1 or L6 carry the load current.
- A clamp or pull-up that sits away from its island takes a 0.2 mm track to the rail. They carry a few milliamps at most.
- Fast signals (CAN TX and RX, SWD, the crystals, the link between the MCUs) go on L1 or L3, next to L2. Slow I/O goes on L6.
- If routing the 3.3 V rails this way gets messy, the fallback the user named is a layer for `+3V3_MAIN` and `+3V3_SPV`.
- Check JLCPCB's 6-layer stackup for a 1.6 mm board before routing: the dielectric between L3 and L4 decides how well those layers are isolated. This was not looked up.

## Ground
Do not split the ground planes. Separate the currents by placement:

- Only the DRV8876 puts load current into board ground, at most 1 A for a second. Place it close to the header's ground pins, so that current does not pass under the MCUs or the accelerator inputs.
- Keep the LMR51610, its inductor and its capacitors in a tight loop near the power entry.
- Put the accelerator dividers and clamps on the quiet side, next to the ADC pins. VSSA goes straight to the plane; the ferrites on VDDA are the only separation.
- Stitch L2 to L5 with vias around the board and next to every layer change of a signal.

## Safety
The contactor high-side supply and the path the supervisor uses to cut it are on this board.

## Expected result
`just vcm ci-hardware` passes: ERC clean, DRC with 0 violations, 0 unconnected items and 0 schematic parity issues.