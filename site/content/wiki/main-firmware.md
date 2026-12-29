---
title: VCM main firmware
category: Firmware
tags: [vcm, software]
created: 2024-05-25
---

The firmware that runs on the main microcontroller of the [[vcm]].

The binary is in
[`ecus/vcm/firmware/main`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/vcm/firmware/main). So far it only
starts up. Its behaviour will be in `crates/vcm-control`, built as
[[firmware]] describes.

# Modules

The application is one [[firmware#step|step function]] made of these
parts. The step function, the heartbeats, the contactors and the fault table exist. The
other parts are planned.

| Part | Does | Specified under |
| --- | --- | --- |
| Driver inputs | Turns the accelerator signals into a pedal position with the pedal calibration, and checks the brake and gear lever switch pairs | [[accelerator]] |
| Heartbeats | Tracks whether the inverter, each BMS and the monitor still send valid messages | [[safety#fault-reactions]] |
| Vehicle state | Off, on, ready, drive, charge and fault, with wake and sleep | [[vcm#operating-states]] |
| Contactors | Runs the closing and opening sequences through the BMS controllers and the monitor | [[contactors#states]] |
| Direction | Steps between R, N and D | [[direction#shifting]] |
| Torque | Turns the pedal position into the torque request, inside the BMS current limits | *TBD* |
| Outputs | Stop and reverse lamps, the EV and fan relays, DCDC EN | *TBD* |
| Faults | Latches each fault and picks the reaction | [[safety#fault-reactions]] |

Charging adds these parts, which are planned too:

- The inlet lock, the status LEDs and the proximity pilot, see [[obc#inlet]].
- The current request to the OBC and the end of the charge, see [[bms#charge-stop]].
- The balancing target, and the checks that end the balancing, see [[bms#balancing-end]].

# Pedal calibration

The rest and full positions of the pedal are parameters of the main
application. The monitor has no parameters and takes the pedal as released
below a fixed level; see [[Monitor firmware#fixed-limits]]. The main
application refuses a calibration whose rest position is above that level.
A host test checks that no accepted calibration and torque map makes the
monitor trip.
