---
title: VCM supervisor firmware
category: Firmware
tags: [vcm, software, safety]
created: 2024-05-25
---

The firmware of the [[vcm]] supervisor microcontroller is
intentionally very simple for two reasons:

- Less code → fewer bugs.
- Less functionality → fewer updates needed.

The application monitors a few different things:

- State of the application in the main microcontroller and the direction it
  has selected, through a serial bus.
- Accelerator pedal inputs, with the [[accelerator#home-switch|home switch]].
- Brake pedal input.
- Torque request sent from the application in the main microcontroller to
  the inverter over [[EV-CAN]].
- Motor rotational speed reported by the inverter.

Its only task is to control the high side output of the VCM and disable
it in case of any faults. This output supplies the coils of the high
voltage contactors. The supervisor enables it only while the
[[safety#interlock|HV interlock loop]], which includes the emergency
switch, is valid. The [[bms|BMS]] controllers switch the low side of the
same coils. A contactor closes only when both the supervisor and the BMS
allow it, as described under [[contactors#roles]].

The firmware is written in Rust. The binary is in
[`ecus/vcm/firmware/supervisor`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/vcm/firmware/supervisor), and the
checks it runs are in [`crates/vcm-supervision`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/vcm-supervision). So far
it has not run on a board.

# Fixed limits {#fixed-limits}

The supervisor has no parameters. Every limit on this page is a constant in
the firmware, and the supervisor stores nothing in flash. A limit changes
only with a new supervisor firmware.

A calibration that the supervisor read from flash or took over the serial
link could be wrong, and the main application could be the one that wrote
it. The checks therefore use only values that follow from the sensor and
the board:

- The accelerator sensor's outputs stay between 10 % and 90 % of its
  supply, and the two add up to the supply. See [[accelerator]].
- The dividers in front of the ADC inputs, from
  [[VCM electrical#accelerator]].

The main application calibrates the rest and full positions of the pedal
for its torque map. The supervisor does not use that calibration. The main
application refuses a calibration whose rest position is outside the
released window under [[#torque]], so its map stays inside what the
supervisor allows.

The limits are provisional until the pedal is built and the torque scale
of the inverter, see [[EV-CAN]], has been measured. The main application and the
supervisor use the same published scale, so if it is wrong the supervisor does not
find it.

# States

The firmware has four states:

```mermaid
stateDiagram-v2
    [*] --> Init: Reset
    Init --> Active: Main application requests activation, interlock closed, pedal released
    Active --> Init: Main application releases safe power
    Active --> Stopping: A fault that allows a stop
    Active --> Fault: Any other fault
    Stopping --> Fault: Main application releases safe power, or does not stop in time
    Fault --> [*]: Next key cycle
```

## Init {#init}

`High side output: off`

After reset, the firmware starts in the `Init` state. All peripherals and
the application are initialized, and then it awaits an activation request
from the main microcontroller.

## Active

`High side output: on`

After the activation request has been received, the high side driver is
activated and all safety-related signals are monitored. The request is
the safe power request in a message that counts on the
[[firmware#sequence|serial link]]. The firmware refuses it while the
[[safety#interlock|HV interlock loop]] is open. It also refuses it unless the
[[accelerator#home-switch|home switch]] of the pedal is closed and ACCEL 1 is below the
released limit under [[#torque]]. A lever that has moved on the sensor shaft, two signals that are
shorted together and a switch with a broken wire therefore keep the contactors open. It refuses the request while
the requested torque is above a limit under [[#torque]]. It also refuses it
until a torque request has counted within the last 100 ms, as described
under [[#torque-missing]]. Otherwise the timeout could trip in the first step in
`Active`.

The firmware also refuses the request while the accelerator signal or
supply is outside the limits under [[#faults]], even for less than the
100 ms the fault needs. An open ACCEL 1 wire reads 0 V, which is below the
released window. Without this check a broken pedal would count as
released.

In `Init` these conditions only refuse the request. They do not latch a
fault, so a main application that is still starting, or a key turned
with the interlock open, is not a fault.

The main MCU may also reset in `Init`, such as for an update. The firmware then waits
for its first message again. See [[firmware#sequence]].

When the main application releases safe power, at key off or at the end of
a charge, the firmware switches the high side output off and returns to
`Init`. That is a normal shutdown, not a fault. The
[[contactors#opening|opening sequence]] describes when it happens.

## Stopping {#stopping}

`High side output: on`

A contactor that opens under load wears, and it can weld. For the faults that allow
it, the supervisor therefore asks the main application to stop the car before it cuts safe
power. The table under [[#faults]] says which faults those are.

The request is the state itself, which the supervisor sends every 10 ms on the
[[firmware#link|serial link]]. The main application answers with a
[[contactors#opening|controlled open]]. It requests zero torque in the same step, and
opens the contactors when the current is below 5 A or after 1 s. Then it releases safe
power, and the supervisor goes to `Fault`.

The supervisor cuts safe power itself in these cases:

- The main application requests more than **10 Nm** in either direction, **100 ms** or
  more after the start of `Stopping`. The answer takes about 30 ms.
- It has not released safe power after **1.5 s**. The [[safety#cell-protection|BMS]]
  waits as long after an open request.
- A fault occurs that does not allow a stop.

The first two are the fault "stop ignored". A stop goes on when its cause goes away.

## Fault

`High side output: off`

The high side driver is off. The supervisor application remains in this state
until the next key cycle, when the VCM goes to sleep and wakes again. A
fault and a release of safe power in the same step lead to `Fault`.

When the main application no longer does what it should, the
supervisor also puts the main MCU's EV-CAN transceiver in standby, which takes
the main MCU off [[EV-CAN]]; see [[VCM electrical#can]]. The table under [[#faults]]
says for which faults. A main application that has stopped the car when it was asked to
stays on the bus.

The supervisor can also reset the main MCU. It does not use that output
yet, and keeps it released in every state.

## Reset for an update {#reset}

The supervisor is updated over EV-CAN, through the main MCU. It accepts the
[[bootloader#reset-request|reset request]] for its own node in `Init` and in `Fault`, where the
high side output is off. In `Active` and `Stopping` it refuses the request, which then has no
effect later. A request in the same step as an activation request wins, and the output stays
off.

It needs no message from the main application for this, so it can be updated whatever version
the main application has. In `Init` it also keeps the main MCU on EV-CAN without waiting for a
message. After a fault that takes the main MCU off EV-CAN, no request can arrive until the next
key cycle.

The service tool can read the version of the supervisor application, see
[[parameters#commands]].

# Faults {#faults}

The following conditions take the application out of the active state.

| Fault | Reaction | Main MCU taken off EV-CAN |
| --- | --- | --- |
| HV interlock loop open | Cuts safe power at once | No |
| Main application unresponsive | Cuts safe power at once | Yes |
| Torque requests missing | Cuts safe power at once | Yes |
| Faulty accelerator signal | Asks for a stop, see [[#stopping]] | No |
| Faulty accelerator supply | Asks for a stop | No |
| Faulty torque request | Asks for a stop | No |
| Faulty direction change | Asks for a stop | No |
| Stop ignored | Cuts safe power at once | Yes |

The open interlock loop does not wait, because someone may be about to touch a part with
high voltage. A main application that is unresponsive cannot be asked. Without torque
requests the supervisor cannot see whether the torque falls. When several faults occur in
one step, one that cuts at once comes first.

## HV interlock loop open

If the [[safety#interlock|HV interlock loop]] opens, this fault is
triggered at once.

## Main application unresponsive

If no message from the main application has counted on the
[[firmware#link|serial link]] for **100 ms**, this fault is triggered. A
message counts when it is new and echoes a message the supervisor sent within
the last 100 ms, so a main application that still sends but no longer
receives is found too.

## Faulty accelerator signal

The supervisor measures ACCEL 1, ACCEL 2 and the sensor supply. This fault is
triggered when one of these holds for more than **100 ms**:

- ACCEL 1 or ACCEL 2 is below **5 %** or above **95 %** of the supply. The
  wire is open or shorted.
- ACCEL 1 and ACCEL 2 added together differ from the supply by more than
  **10 %** of the supply.

Neither check needs the rest or full position of the pedal. The supervisor
scales the three readings back to the sensor through the dividers under
[[VCM electrical#accelerator]] and compares them there. With no supply the
signals have no meaning, so a supply of 0 V also triggers this fault.

A short between ACCEL 1 and ACCEL 2 is found when one output drives the
pair, because both then read the same level and their sum is twice that
level. When both outputs drive the pair equally, both read half the
supply and the sum is the supply. Neither check can tell that from a pedal
at half travel. The home switch then finds the short when the driver lifts off the pedal, because
the pedal counts as released under [[#torque]].

## Faulty accelerator supply

The VCM supplies 5 V to the accelerator hall-effect sensors. The supervisor
measures the supply through the divider and scales it back to the sensor.
This fault is triggered when the supply is outside **4.5 V** to **5.5 V**,
5 V ±10 %, for more than **100 ms**.

A short of the supply to the battery reads as 6.6 V, the full scale of the
input, and triggers this fault.

## Torque requests missing {#torque-missing}

The supervisor reads the torque requests back from [[EV-CAN]]. A request counts
when its CRC is valid and its sequence counter differs from the one in the
request before it. When the main application resends the same frame, its
requests therefore stop counting. A counter that skips a value still counts,
because the supervisor reads only the newest frame in each 10 ms step and can
miss one. The first request after reset has nothing to compare with and
does not count.

This fault is triggered at once when no request has counted for
**100 ms**, ten request periods.

## Faulty torque request {#torque}

The supervisor does not know the torque map of the main application. It
checks the torque request on [[EV-CAN]] against limits that hold for any
map. Accelerating and braking torque are defined under
[[safety#definitions]]. Below **200 rpm** at the motor, about 3 km/h in second gear, the car counts as standing, and
torque in either direction is accelerating torque. The car also counts as
standing when the inverter has not reported a valid speed for **100 ms**.
Regeneration above the creep allowance is then a fault after another 200 ms, if the
pedal is released or a brake switch is closed.

The pedal counts as released while ACCEL 1 is below **20 %** of the supply or the
[[accelerator#home-switch|home switch]] is closed. The sensor rests at 10 %. While the car drives, an
open switch alone is no fault.

This fault is triggered when one of these holds for more than
**200 ms**:

- The pedal is released and the accelerating torque is above the creep
  allowance of **10 Nm**. The car does not creep, so this only leaves room for
  the end of the [[main-firmware#torque-filter|time filter]].
- A brake switch is closed and the accelerating torque is above the creep
  allowance. One closed switch is enough, so a pair that disagrees counts as
  braking.
- The torque in either direction is above **210 Nm**. The main application may
  request at most 200 Nm.

The supervisor does not compare the size of the torque with the pedal
position while the pedal is pressed. A driver who gets more torque than
expected lifts off the pedal or brakes, and the first two limits then
apply. If the main application does not react to the request to stop, the supervisor cuts
safe power 300 ms after the limit was exceeded.

## Faulty direction change {#direction-change}

This fault is triggered at once when the main application changes the direction from
D to R or from R to D while the motor speed is above **500 rpm** in either direction,
about 6.7 km/h in second gear. A change by way of N counts too, because the supervisor
compares D and R with the last direction that was not N. The main application sends the direction
on the [[firmware#link|serial link]].

When the inverter has not reported a valid speed for **100 ms**, the car may be moving.
A change is then a fault too. The main application accepts neither D nor R then.

A car that rolls against the selected direction is no fault, as long as the direction
does not change.

The main application accepts D and R only below a speed that is a
[[main-firmware#driving-parameters|parameter]], and refuses parameters that put it
above 400 rpm. The 100 rpm between the two limits leave room for the MCUs reading the
speed at different times.
