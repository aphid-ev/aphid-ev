---
id: vtzz.9u
title: Show both batteries live in the manager
status: open
priority: P2
created: "2026-12-31T23:45:00.442104817Z"
updated: "2026-12-31T23:45:00.442104817Z"
tags:
  - manager
  - bms
depends_on:
  - mtyu.49
---

## Summary
A page in the manager with the front and the rear pack beside each other: current, pack voltages, state of charge, and the voltage and temperature of every cell. The user asked for this on 2027-01-01.

## Component
`apps/manager`, core library and window.

## Acceptance criteria
- [ ] For each pack: the state of the BMS with its reason, the contactors, safe power, the stack voltage, the output voltage, the current, the state of charge and the current limits.
- [ ] Every cell voltage and every temperature, with the lowest and the highest marked, and the difference between them.
- [ ] The cells that are balanced now are marked, if the messages say so.
- [ ] An unknown value is shown as unknown. A value whose message has stopped is shown as old. A BMS that is silent does not hide the other one.
- [ ] The page only listens. It sends nothing on the bus.
- [ ] Host tests against the fake bus: both packs, one silent pack, an unknown cell and a tripped BMS.

## Implementation notes
- The mockups are on the `manager` wiki page, and they are a proposal. Deviate from them when there is a good reason, such as complexity or bad usability, and say so in the pull request.
- The data is already on Aphid-CAN, in `BmsStatus`, `BmsMeasurements`, `CellExtremes`, `CellVoltages` and `CellTemperatures` of `crates/aphid-can`. All the voltages of a pack take 480 ms and all the temperatures 600 ms.

## Verification
`just host ci`.

## Not verifiable here
Real packs. M10 has a check of the cell voltages against a meter.