---
id: pcez.47
title: Measure the 12 V load while the finished car balances
status: open
priority: P2
created: "2026-12-28T23:32:21.670302773Z"
updated: "2026-12-28T23:32:21.670302773Z"
tags:
  - bms
  - vcm
  - manual
depends_on:
  - m9a5.mv
---

## Summary
After a charge, the contactors stay closed for up to 10 hours while the cells balance, and the battery supplies the 12 V system. That load has not been measured. The user decided on 2026-12-29 to start with 10 hours and to measure the load when the car is built.

## Steps
- Charge the car, leave the cable connected and wait until the balancing runs.
- Read the string current in the manager or from an Aphid-CAN log, for at least 15 minutes. Write down which 12 V loads are on.
- Read the lowest state of charge before and after a full balancing, and the difference between the highest and the lowest cell.

## Expected result
- The string current is below the 5 A that balancing allows.
- The energy taken from the battery in 10 hours, and how many mV the balancing gained.
- The 10 hours on the `bms` wiki page are confirmed or changed.