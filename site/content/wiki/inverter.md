---
title: Nissan Leaf traction inverter
category: Components
tags: [canbus, leaf, inverter]
created: 2024-05-19
---

The traction inverter is the middle unit on the Nissan Leaf drive stack.
It takes high voltage DC from the HV junction box and creates the
three-phase drive current for the [[motor]].

The 80 kW inverter comes from another Nissan Leaf. It controls the motor
and receives torque commands from the Vehicle Control Module (VCM) over
CAN1. The inverter measures HV bus voltage and traction current and
publishes both over CAN1. The VCM compares its DC-link voltage with the
BMS measurements when it decides that
[[contactors#precharge|precharge]] is complete.

This page collects information on the mechanical, electrical and software
interfaces of the Gen 2 80 kW unit.

# Electrical interface

The inverter is driven by 12 V and draws around *TBD* A during full
operation. Its B+ feed is always on and its ignition input comes from the
EV-system relay; see [[LV system#rear-distribution]].

The high voltage inputs contain a considerable amount of capacitance and
should not be connected to the battery without pre-charging first.

## Connector

The main signal connector on the Gen 2 80 kW inverter seems to be a
proprietary connector. There are indications that the same has been used
for the *Toyota Prius Gen 3 inverter* and has the Toyota part number
*G9260-47010*. I will try to order one and confirm this — see the
openinverter thread linked under [References](#references).

![Leaf Gen 2 inverter connector](/static/images/inverter_connector.jpg)
*Nissan Leaf Gen 2 inverter signal connector.*

| Part | Inverter (Male) | Wire Harness (Female) |
| --- | --- | --- |
| Housing, 36p | *TBD* | Toyota G9260-47010 |
| Housing, 13p | *TBD* | Toyota G9266-47010 |
| Terminal 1–45 (small) | *TBD* | TE 1612290-1 |
| Terminal 46–49 (large) | *TBD* | Yazaki 7116-4025 |

**Pinout:**

![Leaf Gen 2 inverter pinout](/static/images/inverter_pinout.png)
*Nissan Leaf Gen 2 inverter signal connector pinout.*

Not all pins are populated.

| Pin | Name | Description |
| --- | --- | --- |
| 14 | EV-CAN High | *TBD* |
| 15 | EV-CAN Low | *TBD* |
| 17 | Resolver S2 | *TBD* |
| 18 | Resolver S4 | *TBD* |
| 19 | Resolver R1 | Excitation coil? |
| 20 | Resolver S1 | *TBD* |
| 21 | Resolver S3 | *TBD* |
| 27 | Resolver R2 | Excitation coil? |
| 42 | Ignition | Connect to Battery+ when ignition is on |
| 44 | Motor Temp GND | *TBD* |
| 45 | Motor Temp | *TBD* |
| 46 (large) | B+ | Battery+, fused with 10 A |
| 47 (large) | B− | Battery−, connect to GND |
| 48 (large) | B+ | Battery+, fused with 10 A |
| 49 (large) | B− | Battery−, connect to GND |

Since the high power 12 V supply is fused at 10 A, 1.5 mm² should be
enough.

The drawing of the control connector face, with the conductor on each pin,
is under [[pinouts]].

## Interlock {#interlock}

The inverter's signal connector has no interlock pins. The 2013 service
manual lists every wired pin on page TMS-25, and they are the ones in the
table above.

In the Leaf the switch is in the PDM, the charger and DC-DC unit that sits on
top of the inverter. The PDM's cover and its bus bar cover press the switch,
and the circuit is on pins 12 and 15 of the PDM connector F23 (pages EVC-159
to EVC-161). The Aphid does not use the PDM.

The [[safety#interlock|HV interlock loop]] therefore passes the inverter by.
The connector may have pins that the manual leaves out. If measuring the
inverter finds an interlock circuit, it goes into the loop.

# CAN interface

The inverter is on the EV-CAN network — a standard ISO 11898-1 CAN bus
with 11-bit identifiers at 500 kbit/s. In the Aphid this is CAN1, where
the inverter is the terminated end opposite the VCM; see
[[EV-CAN#vehicle-buses]].

To keep the inverter happy, three CAN frames need to be sent periodically:

- ID `0x11A`, every 10 ms
- ID `0x1D4`, every 10 ms
- ID `0x50B`, every 100 ms

The messages are described under [[EV-CAN#keep-alives]].

# Start procedure

1. Switch on 12 V power.
2. Initiate CAN communication.
3. Start pre-charging.
4. Connect HV power.

# Stop procedure

1. Request 0 Nm of torque.
2. Disconnect HV power.
3. Switch off 12 V power.

# Cooling

The inverter needs coolant flowing through the cooling circuit. More info
*TBD*.

# References

- Service manuals at [NicoClub](https://www.nicoclub.com/nissan-service-manuals).
- Reverse engineering by [8Dromeda](http://productions.8dromeda.net/c55-leaf-inverter-protocol.html).
- openinverter forums: [(Prius) Gen 3 inverter connector](https://openinverter.org/forum/viewtopic.php?p=60964).
