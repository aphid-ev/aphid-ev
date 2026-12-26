---
title: Nissan Leaf EM57 motor
category: Components
tags: [leaf, em57, electrical]
created: 2024-05-19
---

The Nissan EM57 motor has been used on several different cars over the
years. It sits at the bottom of the Nissan Leaf drive stack and is paired
with the [[inverter]] above it.

The traction motor is an EM57 from a 2014 Nissan Leaf. The inverter
supplies its three-phase power and receives rotor resolver and
motor-temperature feedback.

# Mechanical interface

The motor bolts to the Beetle's original gearbox with the
[Nissan Leaf motor to VW adapter kit](https://bratindustries.net/product/nissan-leaf-motor-to-vw-adapter-kit/)
from Brat Industries. The motor and the inverter were test mounted in the car
with it on 20 September 2026, and both fit in the engine compartment.

## Mounting flange

The kit has three parts between the motor and the gearbox:

- a plate that bolts to the gearbox
- a spacer
- a plate that bolts to the flange of the EM57

![The adapter kit bolted to the gearbox in the engine compartment, with the coupler in the centre](/static/blog/adapter.webp)

![The motor bolted to the adapter kit, seen from the side](/static/blog/motor_fit.webp)

## Output axle

A splined coupler from the kit connects the motor shaft directly to the input
shaft of the gearbox. There is no clutch. The plan is to lock the gearbox in
second gear, with a target top speed of 80 to 90 km/h.

The input shaft of the gearbox ends in a thin pin that sits in the pilot
bearing of the original engine. With the motor there is no pilot bearing, and
the pin is in the way of the motor shaft. It was cut off with an angle
grinder. The kit's page says that 5 to 10 mm may have to be cut.

Couplers are also sold separately:

- [EVcreate flanged coupler](https://www.evcreate.com/shop/drivetrain/flanged-nissan-leaf-motor-coupler/)
- [Brat Industries coupler](https://bratindustries.net/product/nissan-leaf-motor-coupler-2/)

# Electrical interface

## Phase busbars

Coming soon...

## Wiring

The phase and feedback cable drawings are on the
[[HV cables#motor|HV cables]] page, and the feedback connector face is under
[[pinouts]].

## Resolver connector

The resolver output is an 8-pin Yazaki RH connector.

| Part | Motor (Male) | Wire Harness (Female) |
| --- | --- | --- |
| Housing | 7282-8855-30 | 7283-8855-30 |
| Terminal | 7114-4415-02 / 7114-4416-02 / 7114-4417-02 (and -08 variants) | 7116-4415-02 / 7116-4416-02 / 7116-4417-02 (and -08 variants) |
| Wire seal | 7158-3165-90 / 7158-3166-60 / 7158-3167-80 / 7158-3168-80 | same |

**Pinout:**

| Pin | Name | Description |
| --- | --- | --- |
| 1 | Temp | Temperature sensor |
| 2 | Temp | Temperature sensor |
| 3 | Ex | Resolver excitation coil |
| 4 | Sin + | Positive sine output |
| 5 | Sin − | Negative sine output |
| 6 | Cos − | Negative cosine output |
| 7 | Cos + | Positive cosine output |
| 8 | Ex | Resolver excitation coil |

> [!IMPORTANT]
> The resolver calibration is stamped on the motor housing and must be
> written to the traction inverter after replacing the motor or
> resolver. See the YouTube reference below.

# Cooling

The motor needs coolant flowing through the cooling circuit. More info
*TBD*.

# References

- OpenInverter project: [Nissan Leaf Motors wiki](https://openinverter.org/wiki/Nissan_Leaf_Motors).
- Nissan Leaf resolver write: [YouTube walkthrough](https://www.youtube.com/watch?v=Of2vCYgblY4).
