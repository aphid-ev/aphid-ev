---
id: x9bv
title: Build the accelerator sensor mount with its lever and return springs
status: open
priority: P1
created: "2026-12-26T13:59:15.491133792Z"
updated: "2026-12-26T14:04:52.773002437Z"
tags:
  - manual
  - hw
  - safety
---

## Summary
The mount for the Piher PSC-360 in the engine compartment, with a lever for the original throttle cable, two return springs and the home switch. The design is on the `accelerator` wiki page, under Mount and lever.

The user has the sensor, a `PSC360G2-F-2AA-C0025-ERA090-05K` with an electrical angle of 90 degrees and two outputs.

## Steps
- Measure the cable travel at the engine end, from the released pedal to the pedal at the floor, and the highest force needed to pull the disconnected cable back with the pedal connected. Write both on the wiki page.
- Check whether the cable can bend around the sector. If not, use the straight lever.
- Take the lever radius from the table on the page, and choose the springs from the measured force.
- Choose the microswitch and place it at the rest stop, so that it opens after 1 to 5 degrees of lever movement.
- Draw and make the mount, the lever and the two stops.

## Safety
The springs and the stops are what brings the torque request to zero when the driver lets go of the pedal.

## Expected result
- The lever turns 75 to 80 degrees between the released pedal and the floor, and never reaches the end stop from the pedal.
- APPS1 is between 0.5 V and 0.75 V at rest and below 4.5 V at full pedal.
- The lever returns to the rest stop from any position with either spring removed, and with the cable disconnected.
- The home switch is closed at rest and opens before APPS1 reaches 20 % of the supply.