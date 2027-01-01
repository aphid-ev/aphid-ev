---
title: DIY VCM
category: Components
tags: [canbus, vcm, electrical, software]
created: 2024-05-20
---

While re-using all of the power electronics from the donor cars makes
sense, the plan is to design a custom version of what Nissan call a VCM
(Vehicle Control Module) — and the same nomenclature is used here. The
VCM is the control unit that manages all the main functions of the
vehicle and coordinates the other components.

The DIY VCM is the main vehicle ECU. It uses two processors: a main
processor for vehicle control and a supervisor that checks it independently. The VCM handles driver inputs, torque requests,
inverter and charger communication, contactor power authorization, cooling,
and brake-light control.

The hardware and firmware are in the
[aphid-ev](https://github.com/aphid-ev/aphid-ev) repository. The board is
in [`ecus/vcm/hardware`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/vcm/hardware), the firmware for both
microcontrollers in [`ecus/vcm/firmware`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/vcm/firmware), and their
logic in [`crates/vcm-control`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/vcm-control) for the main MCU,
[`crates/vcm-supervision`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/vcm-supervision) for the supervisor, and
[`crates/vcm-common`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/vcm-common) and
[`crates/ev-can`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/ev-can) for both. [[firmware]] describes the
split.

See also: [[VCM requirements]] for the design targets and
[[VCM electrical]] for the circuit behind each pin and the parts chosen.

# Safety

Since this VCM controls a car moving at high speeds and interacts with an
electrical system containing dangerous voltages, safety is very important.
There are two major things that need to be managed by the safety system:

- Traction torque
- High voltages

See [[safety]] for the full system view.

## Safe state

In case of a critical failure, the car is taken to a safe state by
commanding zero torque and, for faults requiring HV shutdown, opening the
battery contactors. This prevents the motor/inverter from producing torque
and removes the risk of electrical injury. See the fault state under
[[#operating-states]].

## VCM safety design

The VCM has dual microcontrollers: one runs the main application, the
other monitors critical signals and verifies that the main application is
executing as expected. The two communicate over a serial link.

- Both MCUs read and cross-check the dual-channel input from the
  accelerator pedal.
- The supervisor MCU has read access to the EV-CAN bus and verifies the
  torque request from the main application is reasonable.
- The supervisor MCU controls the high-side switch for the precharge and
  main contactors, enabled only while the
  [[safety#interlock|HV interlock loop]] is valid.
- The [[bms|BMS]] controllers, not the VCM, switch the low side of the
  contactor coils. See [[contactors#roles]].
- The main MCU sends watchdog counters over the serial port.
- The supervisor MCU can disable the EV-CAN transceiver and, as a final
  option, reset the main MCU.

# Operating states {#operating-states}

- **Off:** the main contactors and EV-system relay are open. The VCM
  sleeps on its always-on supply. The BMS controllers sleep unless they
  are keeping themselves alive, and so does the [[display]]. Traffic on
  Aphid-CAN wakes them; see [[Aphid-CAN#sleep]]. The key or a charge cable on the
  proximity pilot wakes the VCM.
- **On:** the key is in RUN. The control networks and switched EV loads are
  powered. The VCM closes the main contactors as soon as its safety checks
  pass and precharge is complete, without waiting for the driver. The gear
  lever is ignored and the torque is zero.
- **Ready:** the driver has turned the key to START, the contactors are
  closed and no fault is latched. The [[display]] shows a green READY. The VCM
  now accepts a direction, and the torque stays zero until it has one.
- **Drive:** a direction has been accepted, which takes the brake and
  [[main-firmware#charge-cable|no charge cable]]. The VCM may command traction or
  regenerative torque. READY stays lit.
- **Charge:** PP detection initiates the sequence, also with the key off.
  The VCM inhibits drive, locks the inlet and pulls in the EV relay, which
  powers the OBC and the coolant pump. The contactors close through the
  normal precharge sequence, and the OBC derives the permitted current from
  CP. The VCM keeps the charge current within the limits of the BMS
  controllers and [[bms#charge-stop|ends the charge]] at a set cell voltage. The
  stop button beside the inlet also ends it. When the charge current has stopped, the VCM
  unlocks the inlet. The contactors stay closed while the cells
  [[bms#balancing-end|balance]], for at most 10 hours and only while the cable is
  connected. After that the VCM opens them and goes back to sleep.
- **Fault:** torque is commanded to zero. For faults requiring HV shutdown,
  or if the main VCM processor stops responding on the internal
  communication bus, the safety processor removes the high-side
  contactor-coil supply so the contactors open.

A service tool can put the VCM in the [[main-firmware#service-mode|service mode]]
in the Off, On and Fault states. The contactors then open and stay open until
the key has been off.

The key starts the car in two steps. RUN makes the high voltage available,
and START makes the car ready to drive:

```mermaid
stateDiagram-v2
    [*] --> Off
    Off --> On: Key to RUN
    On --> Ready: START requested, contactors closed, no fault
    Ready --> Drive: Direction accepted
    Drive --> Ready: Neutral
    On --> Off: Key off
    Ready --> Off: Key off
    Drive --> Off: Key off
```

The diagram leaves out charging and faults.

The driver can turn the key to START before the contactors have closed. The
VCM remembers it and enters Ready as soon as they are closed. It forgets the
request when the key is turned off or a fault is latched, so the driver has
to turn the key to START again after either. The
[[main-firmware#input-faults|driver input faults]] do not count here.

The [[contactors]] page describes precharge, and the
[[obc#inlet|charge inlet]] section describes the PP and CP signals.

# Hardware

The PCB is created in the open source [KiCad](https://www.kicad.org/)
software.

## Enclosure

The enclosure is the pretty robust Cinch ModICE ME-MX 24. See
[[VCM requirements#enclosure]] for part numbers. The
[[bms#packaging|BMS controllers]] are bare boards inside the batteries and do
not use it.

## Microcontrollers

The main firmware runs on an STM32G491RE, which has 512 KB of flash and
64 pins, with a separate 48-pin STM32G431CB as its supervisor. Every DIY ECU
except the [[display#mcu|display]] uses the STM32G4 family, so one
bootloader and one HAL cover nearly the whole car.
The main MCU is the same part as in the [[bms]] controllers, so they share one
flash layout. The pin count is under [[VCM electrical#timers]].

The STM32G474 was considered for its dual-bank flash, which would let an
update be written to the idle bank and swapped in once checked. Firmware is
flashed over CAN in the garage, and an ECU whose update fails stays in the
bootloader until it is flashed again, so bank swap is not worth a second
part. The G474's other extras, such as the high-resolution timer and the
extra ADCs, are for power conversion, which the VCM does not do.

The supervisor is a separate chip, with its own supply and clock, rather than
a second core on the main MCU's die. Two cores on one die share the supply,
the clock, the reset and the CAN peripheral, so a single hardware fault
could stop both the controller and its supervisor.

## I/O {#io}

The board carries the 40-position ModICE ME-MX header, which takes two
20-way Molex MX-150 plugs. A header contact carries 10 A. Plug A has the
inputs and the CAN buses. Plug B has the supply and the outputs. Every
branch of the harness then lands on one plug.

Positions 1 to 10 are on one row of a plug and positions 11 to 20 face
them on the other row, so position n faces position n + 10.

| Pin | Plug A, black | Pin | Plug A, black |
| --- | --- | --- | --- |
| 1 | EV-CAN H | 11 | EV-CAN L |
| 2 | Aphid-CAN H | 12 | Aphid-CAN L |
| 3 | ACCEL 5V | 13 | ACCEL GND |
| 4 | ACCEL 1 | 14 | ACCEL 2 |
| 5 | BRAKE 1 | 15 | ACCEL HOME |
| 6 | IGN | 16 | BRAKE 2 |
| 7 | D1 | 17 | D2 |
| 8 | R1 | 18 | R2 |
| 9 | PARK BRK | 19 | INTLK |
| 10 | Unused | 20 | CRANK |

| Pin | Plug B, light grey | Pin | Plug B, light grey |
| --- | --- | --- | --- |
| 1 | B+ | 11 | B+ |
| 2 | GND | 12 | GND |
| 3 | SAFE PWR | 13 | STOP |
| 4 | REVERSE | 14 | DCDC EN |
| 5 | EV CTRL | 15 | FAN CTRL |
| 6 | Unused | 16 | Unused |
| 7 | LOCK A | 17 | LOCK B |
| 8 | LED RED | 18 | LED GRN |
| 9 | PP | 19 | INLET GND |
| 10 | LOCK FB | 20 | CHG STOP |

The pinout comes from the wiring model. [[pinouts#vcm]] has the drawing of
both plugs with the conductor on each pin, and
[[VCM requirements#connectors]] has the part numbers.

The drawing shows every VCM port and what it connects to. A name that
starts with `ic_` is a branch connector on the way to the device.

![Schematic of the VCM with every port and a label naming what it connects to](/static/generated/wiring/vcm_i_o.svg#inline "VCM I/O")

The driver's inputs in one schematic: the key, the two brake switches with
their feeds, and the accelerator sensor on the VCM's 5 V supply.

![Schematic of the key, the two brake switches with their feeds, and the accelerator sensor, with their lines to the VCM](/static/generated/wiring/driver_inputs.svg#inline "Driver inputs")

The harness drawings of the branches to these inputs are on the
[[Cab loom]] page.

### EV-CAN (high/low)

Used to communicate with [[EV-CAN]] nodes: the Nissan Leaf inverter and
the [[obc|Mitsubishi OBC/DC-DC]]. Available to both the main and the
supervisor microcontroller.

### Aphid-CAN (high/low)

Used to communicate with the DIY vehicle systems: the front and rear
[[bms|BMS]] controllers, and the planned [[display]].
Only available to the main controller. See [[Aphid-CAN]].

### Safe power (SAFE PWR)

High side driver providing +12 V to the high side of the main and
precharge high voltage contactors.

### Supply (B+ and GND)

The VCM's only supply. It is always live, behind a 10 A fuse in the
[[LV system#rear-distribution|rear EV fuse box]], and also feeds the
high-side outputs. The ignition input wakes the VCM's power circuitry, and
the VCM then holds itself on from this feed.

B+ and ground have two pins each. The fuse is 10 A, which is the rating of
one header contact, so two pins keep each contact at 5 A or less. Each ground
pin has its own lead to the ground stud, so one open terminal does not
lift the VCM off ground.

### Interlock (INTLK)

The end of the [[safety#interlock|HV interlock loop]]. The pin carries
12 V while the loop is closed.

### Relay and lamp outputs

EV CTRL and FAN CTRL are high-side outputs that feed the relay coils in the rear
EV fuse box. EV CTRL pulls in the EV relay and the pump relay together, and
FAN CTRL the radiator fan relay. STOP and REVERSE are high-side outputs
that feed the stop lamps and the reverse light directly. They are designed
for LED lamps; see [[VCM electrical#outputs]].

### Ignition

The key switch keeps its original job. It takes its feed from the Beetle's
own wiring and switches the Beetle's original ignition circuits. The VCM
taps its RUN and START terminals as two inputs; see
[[LV system#original-system]].

+12 V when the ignition switch is in the ignition (RUN) position.

### Crank

+12 V when the ignition switch is in the crank (START) position. The car has
no starter. START is the driver's request to make the car ready to drive;
see [[#operating-states]].

The key hangs off the cab loom on its own branch, so the key loom unplugs as one.

### Accelerator input (ACC1/ACC2)

The accelerator pedal uses a dual-channel analog position sensor so the
VCM can cross-check the two signals. See [[accelerator]] for the signal
levels and the sensor.

ACCEL HOME is a switch at the rest stop of the lever, closed to ACCEL GND
while the pedal is released. Both microcontrollers read it. See
[[accelerator#home-switch]].

### Brake input (BRAKE1/BRAKE2)

The original brake switches connect independently to the VCM. Brake input
requests regenerative braking, activates the brake lights, and prevents
positive accelerator torque while the brakes are applied. Each switch has
its own 12 V feed; see [[LV system#brake-switch-feeds]].

### Direction input (DIR_F1/DIR_F2 and DIR_R1/DIR_R2)

Input from the [[direction]]: two complementary switch lines per direction
from the sprung gear lever. Each pull steps the state along R, N, D. The
VCM accepts a step into D or R only while the car is stopped with the brake
applied. The parking brake switch uses a fifth input on the same connector.

### Charge inlet

Seven signals serve the [[obc#inlet|charge inlet]], besides the DC-DC
enable to the OBC:

- The proximity pilot input. It is also a wake source, and reading it as an
  analogue value gives the cable's current rating.
- Two H-bridge outputs for the [[obc#lock|inlet lock]] motor, which draws
  at most 650 mA for up to one second.
- The lock feedback input, a switch closed to ground while locked.
- Two outputs for the red and green status LEDs. The green LED pulses
  while charging, so its output needs PWM or a software blink.
- The stop button input, a switch closed to ground.

The feedback switch, the LEDs and the button share one ground return pin. The car does not
charge with the lock left out.

### External 5 V feed

5 V supply for the accelerator sensor. The brake switches and the gear
lever switches take 12 V from the fuse boxes instead.

# Firmware

The firmware is developed in [Rust](https://www.rust-lang.org/), both
because it provides a lot of nice safety features and because it is
pleasant to work with.

## Bootloader

Both microcontrollers run the [[bootloader|CAN bootloader]] that the other
DIY ECUs use, so the firmware is updated without opening the enclosure. The
main MCU is updated over Aphid-CAN, which is on the
[[Aphid-CAN#service-socket|service socket]]. The supervisor is only on EV-CAN. It is
updated through the main MCU, which forwards the frames in its
[[main-firmware#service-mode|service mode]]. Each has its own build of the bootloader, with its
own [[bootloader#node-ids|node ID]]. [[VCM electrical#mcu-link]] has the CAN pins and the option
bytes that keep an MCU out of ST's ROM bootloader.

## Supervisor application

The supervisor MCU runs a fairly simple application that
monitors the main application and can disable the high voltage contactors
if something goes wrong. See [[Supervisor firmware]].

## Main application

See [[Main firmware]].
