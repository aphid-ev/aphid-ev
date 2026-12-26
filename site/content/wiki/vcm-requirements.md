---
title: VCM requirements
category: Electronics
tags: [vcm, software, safety, hardware, electronics]
created: 2024-05-30
---

This page collects the main requirements for the DIY VCM. Even though it
will likely never be formally tested, it is a useful thing to have a grasp
of before finalizing the design — and good documentation for future
reference. The overall reasoning behind the safety choices is in the
[[safety]] post.

# Environmental

The VCM will be mounted inside the driver compartment, but it still needs
to be fairly rugged. Since the car will be driven in Sweden, low
temperatures are more likely than really high ones — though it may end up
a nice-weather-car.

## Ingress protection

The VCM shall have **IP67** ingress protection.

## Temperature

The VCM shall be designed for an operating temperature of **−40 to +60 °C**.

## Condensation

The enclosure shall be fitted with a GoreTex breather membrane to prevent
internal condensation.

# Electrical

## Supply voltage

The VCM shall be designed for a nominal voltage of **12 VDC** but be fully
operational between **8 to 18 VDC**.

## Supplies

The VCM shall have one supply, always live behind a **10 A** fuse, which
also feeds the high-side outputs. Its own consumption shall be:

- Operational: **100 mA**
- Sleep: **0.5 mA**. This counts the current that the VCM's inputs draw
  from circuits that stay live while it sleeps.

The ignition and crank signals from the key are digital inputs that draw
less than **10 mA** each. The ignition input wakes the VCM.

## High side driver

The high side driver shall be able to supply **3 A** continuously, and
**10 A** during inrush events. It shall be supplied from the VCM's one
supply.

## Lamp outputs

The stop and reverse lamp outputs shall be designed for **LED lamps**. An
output shall carry one 27 W bulb at most.

## Low side drivers

The low side drivers shall be able to sink **1 A** continuously, and
**5 A** during inrush events. They shall be grounded to two separate pins
on the connectors.

# Mechanical

Most mechanical properties are set by the ModICE enclosure.

## Enclosure

The VCM shall use the Cinch ModICE ME-MX enclosure with breather vent.

Part number: **581-01-30-075**

## Connectors {#connectors}

The VCM shall use the Cinch ModICE ME-MX header with two 20-pin Molex
MX150 connectors. A header contact carries **10 A**.

Part number: **581-01-40-011**

Matching wire harness connectors:

- Keying A (black): Molex MX150 **33472-2001**
- Keying B (light gray): Molex MX150 **33472-2002**

Pin terminals:

- 14–16 AWG (1.5–2.5 mm²): **33012-2001**
- 18–20 AWG (0.5–0.75 mm²): **33012-2002**
- 22 AWG (0.34 mm²): **33012-2003**

## Mounting

The VCM shall be mounted using **2 × M6** screws with washers. The
distance between the mounting holes is **101.6 mm** (4″).

# I/O

The VCM shall have the signals of the pinout under [[vcm#io]], which is
generated from the wiring model. Three of the 40 positions are spare I/O.

# Functional states

The VCM's states are the vehicle [[vcm#operating-states|operating states]]:
off, on, ready, drive, charge and fault.
