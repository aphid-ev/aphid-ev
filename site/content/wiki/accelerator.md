---
title: Accelerator pedal sensor
category: Components
tags: [hardware, electronics]
created: 2026-11-23
---

The accelerator position reaches the [[vcm#io|VCM]] as two analog signals
from one sensor. The electrical interface is fixed. The sensor is bought, and
its mount is not built.

# Electrical interface

| Signal | Level |
| --- | --- |
| 5 V | Sensor supply from the VCM |
| GND | Sensor ground at the VCM |
| APPS1 | 0.5 V at rest, rising to 4.5 V at full pedal |
| APPS2 | 4.5 V at rest, falling to 0.5 V at full pedal |

Both outputs are ratiometric to the 5 V supply. Because one rises while the
other falls, the two always add up to the supply voltage. A drifting supply
or a lost ground breaks that sum. A short between the two signals breaks it
too, unless both outputs drive the short equally: then both read half the
supply, as at half travel. A signal below 0.5 V or above 4.5 V means an
open or shorted wire.

The [[Supervisor firmware#faults|supervisor]] checks each signal against its
window and the sum of the two against the supply.

# Sensor options

**Original pedal with a cable-driven sensor.** This is the preferred
option. The Beetle's original pedal and throttle cable stay. In the engine
compartment the cable turns a Piher PSC-360 rotary sensor instead of a
carburettor lever. The pedal looks original and the sensor leads to the VCM
are short. The cable, a lever and the return springs have to be built.

**Off-the-shelf pedal.** A complete pedal assembly from a production EV or
hybrid, such as a Tesla or a Prius, replaces the original pedal. It has two
sensor channels and its return springs built in, and needs no cable. It
does not look original, and its leads run the length of the car.

Either option uses the interface above, so the wiring model and the VCM do
not depend on the choice.

# Piher PSC-360 {#psc-360}

The sensor for this car is the Amphenol Piher
`PSC360G2-F-2AA-C0025-ERA090-05K`, Mouser number
[531-PSC36GF2C25ER95K](https://www.mouser.se/sv/ProductDetail/531-PSC36GF2C25ER95K).

| Part of the code | Meaning |
| --- | --- |
| PSC360G2 | Flange mount, 6 mm shaft |
| F | Shaft with a flat |
| 2AA | Redundant, two analog outputs |
| C0025 | One rising and one falling output |
| ERA090 | Electrical angle of 90° |
| 05 | 5 V ±10 % supply |
| K | -40 °C to 125 °C |

Facts from the Piher PSC-360 datasheet, revision 260225:

- Hall-effect rotary sensor with a 6 mm shaft and endless rotation. The
  magnet on the shaft is the only moving part.
- The redundant version has two independent analog outputs on four leads:
  supply, ground, signal 1 and signal 2. It draws 17 mA from 5 V ±10 %.
- The outputs are ratiometric and swing between 10 % and 90 % of the
  supply. The output function for redundant versions has one rising and
  one falling output.
- The electrical angle is ordered between 40° and 360°. This sensor has 90°.
- Linearity is ±1 %, resolution up to 12 bit.
- Operating temperature is -40 °C to 125 °C.
- The sensor has 245 mm fly leads of 0.35 mm² and no connector. Brown is
  the supply, blue the ground, black signal 1 and white signal 2.
- A version with a lever on the shaft exists, and a mounting plate can be
  ordered with it.
- Ferromagnetic material close to the sensor can affect its linearity.

The full-redundant version has separate supply and ground leads for each
output, six leads in total. The VCM has one accelerator supply, so the
four-lead redundant version fits.

# Mount and lever {#mount}

This is the plan for the cable-driven sensor. Nothing is built, and the
travel of the cable has not been measured. The dimensions and the output
functions of the sensor come from the
[PSC-360 datasheet](https://www.farnell.com/datasheets/3917033.pdf).

## Angles {#angles}

The lever turns 78° over the full travel of the cable, inside the sensor's
electrical angle of 90°.

The electrical angle is centred on 180° of the shaft, so it runs from 135° to
225°. Outside it the outputs stay at 10 % and 90 %. The angles in the table
count from its start, and the voltages are for a 5 V supply.

| Position | Angle | APPS1 |
| --- | --- | --- |
| Start of the electrical angle | 0° | 0.50 V |
| Rest stop | 4° | 0.68 V |
| Released limit of the supervisor, 20 % | 11.25° | 1.00 V |
| Full pedal | 82° | 4.14 V |
| End stop | 86° | 4.32 V |
| End of the electrical angle | 90° | 4.50 V |

Signal 1 rises when the shaft turns clockwise, seen from the shaft end. If the
cable pulls the lever the other way, signal 1 and signal 2 change places.

## Lever {#lever}

The lever is a sector with a groove that the cable lies in. The cable then
pulls at the same radius over the whole travel, and the angle follows the
cable in proportion. A straight lever works too, but its angle does not follow
the cable in proportion, and the cable moves sideways as it turns.

The radius to the centre of the cable follows from the measured travel:

| Cable travel | Sector radius | Straight lever, centred on 90° to the cable |
| --- | --- | --- |
| 30 mm | 22.0 mm | 23.8 mm |
| 35 mm | 25.7 mm | 27.8 mm |
| 40 mm | 29.4 mm | 31.8 mm |
| 45 mm | 33.1 mm | 35.7 mm |
| 50 mm | 36.7 mm | 39.7 mm |
| 60 mm | 44.1 mm | 47.7 mm |

Measure the travel at the engine end of the cable, from the released pedal to
the pedal at the floor. Check also that the cable can bend around the sector.
If it is too stiff, use the straight lever.

The lever turns on its own bearing in the mount. The datasheet gives no load
limit for the sensor shaft, so the shaft carries neither the cable nor the
springs. The shaft is 6 mm with a flat, 5.0 mm across and 8 mm long. The lever
drives it through a hole with the same flat. A clamp on a round shaft could
slip, and both outputs would then be wrong in the same way.

The mount has a stop for the rest position and one for the end. The floor
stops the pedal before the lever reaches the end stop, so the driver's foot
does not load the cable against the mount. The cable has a little slack at
rest, so that the lever rests on its stop and not on the cable.

## Springs {#springs}

Two extension springs pull the lever to the rest stop. Each has its own hole
in the lever and its own anchor in the mount, so one broken part cannot
release both.

Either spring alone has to return the lever, the cable and the pedal from any
position. Pull the disconnected cable back from the engine end with a spring
scale, with the pedal connected, and note the highest force. Each spring
should give at least twice that force at the cable, also at rest, where it is
weakest. The force at the cable is the spring force times the spring's distance
from the pivot, divided by the sector radius.

Test it by taking off one spring at a time, and by disconnecting the cable.

## Mount {#sensor-mount}

- The sensor body is 37 mm by 40 mm. Two M4 screws, 32 mm apart, hold it
  through curved slots, so the body can be turned to set APPS1 at rest.
- The mount is aluminium. Steel close to the sensor can affect its linearity,
  so the springs, their anchors and the bearing sit on the far side of the
  lever.
- The leads leave the sensor downwards, to keep water out.

# Home switch {#home-switch}

A microswitch at the rest stop tells both MCUs of the VCM that the lever is at
rest. It is on the ACCEL HOME pin of the VCM, beside ACCEL 2. The switch wire
runs in the same cable and through the same connectors as the sensor's wires,
and the switch returns through ACCEL GND. The circuit is under
[[vcm-electrical#accel-home]].

The switch senses the lever and not the sensor shaft. It finds two faults that
the checks on the two signals do not find:

- **The lever has moved on the sensor shaft.** Both outputs still add up to
  the supply. If the reading at rest is too high, the car gets torque with the
  pedal released.
- **The two signals are shorted to each other** and both outputs drive the
  short equally. They then read as half travel.

The switch does not help when the cable sticks, because the lever is then not at rest.

The switch closes to ground at rest. A broken wire then reads as a pressed
pedal and a wire shorted to the chassis as a released one. These rules
make both safe:

- The supervisor allows safe power only when the switch is closed and APPS1 is
  below the released limit.
- While driving, the pedal counts as released when either of them says so, in both MCUs. A broken
  wire therefore does not stop the car on the road, only the next start.
- The main application records a [[main-firmware#home-switch|fault]] when the two contradict each
  other.
- The main application stores a new rest position only while the switch is
  closed, and only when asked to. If it learned the position at every start,
  it would hide a lever that has moved.
- It stores a new [[main-firmware#pedal-calibration|full position]] only while the switch is open.

The switch has to open after 1° to 5° of lever movement, before APPS1 reaches
the released limit. At 30 mm from the pivot, 3° is 1.6 mm. The rest stop takes
the force of the lever, not the switch. The switch has to be sealed and made
for currents of a few milliamperes.

# To decide and build

- The cable travel and the force to pull the cable back, measured in the car.
- The return springs, from that force.
- The microswitch.
- The connector on the fly leads.

A cable that sticks holds the pedal position. The VCM blocks positive
torque while the brakes are applied, which covers that case.
