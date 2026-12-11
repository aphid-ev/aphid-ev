---
title: Coolant pump
category: Electronics
tags: [hardware, electronics]
created: 2024-06-26
---

The coolant pump circulates coolant through the radiator, the
[[obc#cooling|OBC/DC-DC]], the [[inverter#cooling|inverter]] and the
[[motor#cooling|motor]], which sit in series in one loop.

The pump is a Bosch PAD, part number **0 392 023 004**. It is a 12 V pump
with a brushless motor and two terminals. It has no speed input and no
speed output, so it runs at full speed whenever it has power.

The earlier plan was the Nissan Leaf pump, which takes a PWM speed command
and returns a tacho signal. The Bosch pump needs neither, which frees two
pins on the [[vcm#io|VCM]].

# Electrical

| Property | Value |
| --- | --- |
| Nominal voltage | 12 V |
| Current | 0.8 A to 1.1 A at 13 V, rising with the flow |
| Flow | 900 l/h at 0.1 bar |
| Duty | Continuous, S1 |
| Protection | IP 69K |
| Weight | About 0.3 kg |

The curve in the datasheet runs from about 0.2 bar at no flow to about
1300 l/h at no back pressure. The pressure drop of the loop is not known,
so measure the flow through the complete loop on the bench.

# Connector

The pump's two-pin connector mates with the AMP housing **1-967412-2**,
coding A.

| Pin | Function |
| --- | --- |
| 1 | +12 V |
| 2 | GND |

The polarity comes from the dimensional drawing in the datasheet, which
marks plus at pin 1. The datasheet has no circuit diagram, so check the
marking on the pump before connecting it.

# Control

The pump has its own 10 A fuse and relay in the rear EV fuse box, and
grounds to the body where it sits. The pump relay shares its control line
with the EV relay, so the pump runs whenever the EV system is on, for
driving and for charging. The VCM controls a separate relay for the
radiator fan; see [[LV system#rear-distribution]].

![Schematic of the VCM and rear EV fuse box driving the coolant pump and radiator fan](/static/generated/wiring/cooling_system.svg#inline "Cooling system")

The VCM cannot see a stalled pump, because the pump has no tacho signal.
A stall shows only as a rising temperature in the inverter's `0x55A`
message on [[EV-CAN]].

# References

- Bosch datasheet "PAD 12 V", part number 0 392 023 004
