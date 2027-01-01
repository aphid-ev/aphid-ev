---
title: Safety architecture
category: Architecture
tags: [safety, architecture]
created: 2024-05-30
---

The safety systems are designed to protect against two main cases:

- Unexpected torque from the motor leading to unwanted acceleration or
  braking.
- Access to the high voltage rails.

The same method is used to reach a safe state for both:

> [!IMPORTANT]
> Opening the battery contactors will both prevent the inverter/motor
> producing torque **and** cut access to high voltage components.

The general idea is to have a dual-channel system for all safety functions
such that **a single error will never cause a dangerous situation** and
**a single error is always detected**.

*TBD: Safety architecture drawing.*

# Electrical safety

The traction HV system is isolated from the vehicle chassis and operates as
a floating system. No active on-board isolation monitor is currently
planned. A monitor measures through a resistance to the chassis, which adds
leakage of its own. Insulation resistance is instead measured with an insulation
tester (megger) after the HV parts are assembled and after every service of them.
A fault that appears between two services is not found until the next one.

## HV interlock loop {#interlock}

A high-voltage interlock loop passes through the HV components and
enclosures, except the [[obc|Mitsubishi OBC/DC-DC]] and the
[[inverter#interlock|inverter]], and includes a
driver-accessible emergency switch. A valid loop permits the supervisor
in the VCM to enable a high-side driver that supplies the
battery contactor coils. The BMS controllers independently complete the
coils' low-side paths, so contactors require authorization from both the
VCM safety path and the relevant BMS.

The loop is fed from a low-current fuse in the primary distribution box
and terminates at the VCM; see [[LV system#primary-distribution]].

Inside the front pack the loop passes through the MSD, so pulling the MSD
opens it. The schematic shows the loop from its fuse to the VCM, and the safe power
the VCM feeds to the contactor coils in both packs while the loop is closed.

![Schematic of the interlock loop from the primary fuse box through the emergency stop, the battery packs and the HV junction box to the VCM, and the safe power from the VCM to both packs](/static/generated/wiring/interlock_and_safe_power.svg#inline "Interlock and safe power")

The harness drawing of the interlock leads at the battery packs is on the
[[Rear loom#battery-signals|Rear loom]] page.

# Functional safety

The VCM's supervisor independently monitors the accelerator
channels, brake inputs, and torque requests sent by the main processor.
Those checks and the internal processor architecture belong to the VCM
design rather than the vehicle harness. At the external electrical
interface, the supervisor controls the high-side driver supplying
the battery contactors and removes contactor power as a last resort if the
main processor stops responding on their internal communication bus or
another shutdown condition is detected.

The [[vcm]] and [[Supervisor firmware]] pages describe the VCM side. The
vehicle-level fault behaviour is described under
[[vcm#operating-states|operating states]].

# Fault reactions {#fault-reactions}

The VCM main processor decides how to react to a fault. The supervisor and
the BMS controllers act on their own only for the faults they detect
themselves. [[faults|Fault codes]] lists the faults of the VCM with their
probable causes. [[contactors#roles]] describes who switches what, and
[[contactors#opening]] the two ways to open:

- A controlled open first commands zero torque and zero charge current,
  then waits until the current is below 5 A, or at most 1 s.
- An immediate open commands every contactor open in the next 10 ms frame.

Cutting safe power opens every contactor at once, whatever the current. A contactor that
opens under load wears, and it can weld. The supervisor therefore asks the VCM main processor for a
controlled open first, except where the table says that it cuts safe power.

Every fault latches, unless the table says that the next close is not refused.
The VCM refuses to close the contactors again until
the next key cycle, and clears the BMS trips with the fault clear bit only
if the cause has gone. A key cycle is the VCM going to sleep and waking on
the key or the charge cable. The supervisor's latch clears the same way.
A broken `V_out` lead is the exception. It stays stored in the BMS until the
service tool clears it.

| Fault | Detected by | Reaction |
| --- | --- | --- |
| HV interlock loop open | Supervisor and VCM main | The supervisor cuts safe power at once. The VCM main commands every output open. |
| No message from the VCM main that counts on the serial link for 100 ms, see [[firmware#sequence]] | Supervisor | The supervisor cuts safe power. The VCM main commands every output open when it hears of it. |
| No message from the supervisor that counts on the serial link for 100 ms, or none within 1 s after wake, see [[firmware#sequence]] | VCM main | Immediate open. |
| Inverter status missing on EV-CAN for 100 ms, once it has reported | VCM main | Controlled open. Torque can no longer be confirmed, so the car stops driving. |
| Torque requests from the VCM main missing on EV-CAN for 100 ms, see [[Supervisor firmware#torque-missing]] | Supervisor | The supervisor cuts safe power. The VCM main commands every output open. |
| Any other supervisor fault, see [[Supervisor firmware#faults]] | Supervisor | The supervisor asks the VCM main for a controlled open. It cuts safe power if the torque request is not close to zero after 100 ms, or if safe power is not released after 1.5 s. The VCM main then commands every output open. |
| Contactor command lost for 100 ms | BMS | That BMS opens its outputs and blocks, see [[contactors#bms-rules]]. |
| BMS fast status lost for 100 ms | VCM main | Immediate open on both packs. |
| A BMS not reporting, or still blocked, 500 ms after wake | VCM main | No close. |
| A BMS blocked during a close or while closed, such as after a reset | VCM main | Immediate open on both packs. The BMS does not close again by itself, see [[contactors#bms-rules]]. |
| Front pack commanded closed without precharge, see [[contactors#bms-rules]] | Front BMS | It opens its outputs and blocks. The VCM main commands every output open on both packs. |
| Safe power lost while closed | BMS | Each BMS switches its outputs off and blocks. The VCM main commands every output open. |
| Safe power not seen by both BMS 100 ms after the request | VCM main | No close. |
| A BMS reports a stack voltage fault before a close | VCM main | No close. |
| Safe power present before the supervisor enabled it, or still present 100 ms after release | VCM main | No close. |
| Welded contactor, by the voltages or by an auxiliary contact, see [[contactors#aux-contacts]] | VCM main | No close. The driver is warned. |
| Precharge failed | VCM main | Every output open. Two retries 30 s apart, then latched. |
| `V_out` or `V_stack` unknown, or `V_out` more than 5 V below `V_stack`, for 100 ms while closed or at a check of the close | VCM main | Controlled open. A contactor or a connection has a high resistance, or `V_out` is not measured. |
| `V_out` lead broken, see [[contactors#broken-v-out-lead]] | BMS | The BMS reports `V_out` as unknown until the service tool clears the fault. The VCM main makes a controlled open and refuses every close. |
| `V_link` and the BMS voltages more than 20 V apart for 1 s | VCM main | Recorded. The contactors stay closed, and the next close is refused. |
| Auxiliary contact open while its contactor is closed | VCM main | Recorded. The contactors stay closed, and the next close is refused. |
| Balancing does not converge, see [[bms#balancing-end]] | VCM main | Recorded. Balancing ends and the contactors open. The next close is not refused. |
| Accelerator signal or supply outside its limits for 100 ms, see [[main-firmware#pedal-calibration]] | VCM main | Controlled open. The supervisor finds the same fault and asks for the same. |
| Accelerator home switch and ACCEL 1 contradict each other for 1 s, see [[main-firmware#home-switch]] | VCM main | Recorded. The contactors stay closed, and the next close is refused. The supervisor refuses it too, unless the wire of the switch is shorted to ground. |
| The saved parameters of the VCM cannot be read, or are not accepted, see [[parameters#storage]] | VCM main | No close. The VCM runs on the default values. |
| Brake switches disagree, or gear lever switches in an impossible state, see [[main-firmware#input-faults]] | VCM main | Recorded. The car keeps driving, and the next close is not refused. |
| BMS open request, see [[#cell-protection]] | BMS | Controlled open. |
| BMS trip, see [[#cell-protection]] | BMS | The BMS has opened its own outputs. The VCM main commands every output open on both packs. |

## Cell protection {#cell-protection}

Each BMS looks after its own cells. It estimates the state of charge and
reports, every 10 ms, the charge and discharge current the pack can take.
It lowers these limits as a cell approaches its voltage or temperature
limits, see [[bms#current-limits]], and when its measurements get
[[bms#freshness|old]]. The VCM keeps the inverter torque and the OBC current request
within the lower limit of the two packs. The packs are in series, so the
same current flows through both.

A value outside the limits below makes an open request, so that the VCM can reduce the
current before the contactors open. A contactor that opens under load wears, and it can weld.
The temperature defaults are to be checked against the cell datasheet.

| Condition | Open request |
| --- | --- |
| Highest cell voltage | above 4.15 V |
| Lowest cell voltage | below 3.00 V |
| Cell temperature while charging | outside 0 °C to 45 °C |
| Cell temperature while discharging | outside −20 °C to 55 °C |
| String current | more than 10 % plus 5 A above the reported limit, for a time that depends on how far, see [[#overshoot]] |
| Measurement lost: isoSPI chain or shunt | for 500 ms |

The BMS opens the contactors itself, which is a trip, in two cases:

| Condition | Trip |
| --- | --- |
| String current | above 350 A for 100 ms |
| Open request | an output is still commanded closed after 1.5 s |

- **No delay.** A row without a time acts on the first reading. Cells and temperatures are
  read every 100 ms.
- **While charging.** The battery counts as charging when a charge current above **5 A** has
  flowed for **1 s**, a proposal. A cold car can then drive, although a little regeneration or an
  error of the current sensor looks like a charge.
- **Margin of 5 A.** The charge limit is zero in a full pack. Without a fixed
  margin, an error of the current sensor or a little regeneration would then open
  the contactors while driving.
- **Open request.** The BMS sets the open request with a reason in its fast
  status, and the VCM does a controlled open. The BMS also sets both current limits to zero
  at once. The VCM waits for up to 1 s until the current is below 5 A. The other 0.5 s are for
  the messages, and are a proposal. The request holds with its first reason until the outputs of that BMS are open,
  because a cell voltage recovers when the current falls. After that it lasts as long as its
  cause.
- **Start.** The open request for a lost measurement is also there from the start of the BMS
  until it has read everything once. The BMS is blocked in that time, see
  [[contactors#bms-rules]].
- **Trip.** The BMS opens its outputs at once and reports the reason. It
  stays tripped until the VCM sends a fault clear with every output open and the cause has
  gone.
- **Current above 350 A.** The VCM cannot reduce the current of a short circuit, so the BMS does
  not wait for it.
- **No trip for a voltage or a temperature.** One second more does little to a cell, and its
  temperature changes over minutes. A single wrong reading then leads to a controlled open,
  and not to a sudden loss of power.
- **Broken shunt lead.** It drives the current reading to its limit, the same as
  a short circuit. The BMS of that pack therefore trips after 100 ms, as for a
  current above 350 A. The 500 ms for a lost shunt measurement apply when the BMS can
  tell that the reading is not valid, see [[bms#measurement]].

The open requests and the trips do not depend on the
[[bms#soc|state of charge]] or on the [[bms#current-limits|current limits]].
The BMS compares each measurement with a fixed value. The
one exception is the open request for the string current, which checks that the
VCM keeps to the reported limit. The trip at 350 A does not use the limit. An
error in the estimate or in the calculation of the limits can therefore not
turn off the protection against a high or low cell voltage, a high or low
temperature or a short circuit.

The trip at 350 A acts between 345 A and 355 A, by calculation, when the
[[bms#current-calibration|gain]] is set from the measured value of the shunt. With the
gain left at 1.00, the ±5 % of the shunt alone moves it to between 333 A and 368 A.

The voltages, the temperatures and the current of the trip are BMS parameters, which can only
be written in the [[parameters#safe-state|safe state]]. A parameter can make the protection act
earlier than its default, but not later. The bounds are proposals. The BMS also refuses values
that would make an open request come before its [[bms#current-limits|current limit]] has
reached zero for a temperature, or before the fast fall for a voltage.

| Parameter | Default | Bounds |
| --- | --- | --- |
| Highest cell voltage | 4.15 V | 4.00 to 4.15 V |
| Lowest cell voltage | 3.00 V | 3.00 to 3.30 V |
| Lowest temperature, charge | 0 °C | 0 to 10 °C |
| Highest temperature, charge | 45 °C | 35 to 45 °C |
| Lowest temperature, discharge | -20 °C | -20 to 0 °C |
| Highest temperature, discharge | 55 °C | 45 to 55 °C |
| String current, trip | 350 A | 300 to 350 A |

The times, the 10 %, the 5 A and the 50 A·s are constants in the firmware.

The trip after 1.5 s only acts when the VCM has failed to react. It is the second channel for
the cells, since the supervisor cannot see Aphid-CAN.

### Current above the reported limit {#overshoot}

A small overshoot may last longer than a large one. The BMS adds up over time how far the
current is above the reported limit plus 10 % plus 5 A. While the current is below that, it takes
the difference away again, down to zero. At **50 A·s** it makes the open request.

| Above the limit plus its margin | Time until the open request |
| --- | --- |
| 5 A | 10 s |
| 10 A | 5 s |
| 50 A | 1 s |
| 245 A, a limit that drops to zero at 250 A | 0.2 s |

- **What it finds.** A VCM that does not keep to the limit, also when the current goes up and
  down. It is no model of the temperature of the cells or the fuse.
- **The margin has to stay.** Without it, a small error of the current sensor at a limit of zero
  would add up to an open request.
- **A second overshoot.** After an open request the sum falls by 5 A·s for each second without
  current. A new overshoot within 10 s therefore gets less time.
- **The 50 A·s are a proposal.** They have to leave the VCM and the inverter time to follow a limit
  that drops. A current of 250 A that starts to fall after 0.1 s and is gone after 0.3 s makes no
  request. How fast the inverter follows has not been measured.

# Unintended acceleration or braking

There is a lot of monitoring around making sure the car does not get any
unintended acceleration or braking. As a last resort, the driver-accessible
emergency switch is part of the [[#interlock|HV interlock loop]]. Pushing
it breaks the loop, and the VCM supervisor removes the high-side
supply to the contactor coils.

The switch is an [Auspicious LEB22-1/C](https://www.electrokit.com/nodstopp-22mm-1-pol-nc-230vac-/-3a)
with one normally closed contact. It latches when pushed, so the loop stays
open until someone twists the button to reset it.

## Definitions

### Torque

Motor torque is defined as positive in the direction of forward
acceleration and negative in the direction of reverse acceleration. Here
we only consider motor torque and assume the transmission is in a forward
gear, meaning wheel torque has the same sign as motor torque.

### Speed

Speed is defined in the same direction as torque: a positive speed means
the car is moving forward, negative means it is moving in reverse.

### Accelerating torque

Acceleration is torque in the direction the car is currently moving — in
other words, torque that works on increasing `abs(speed)`.

### Braking torque

Braking is torque in the direction opposite to which the car is currently
moving — torque that works on decreasing `abs(speed)`.

## Error cases

The table below defines identified safety issues that could lead to
unwanted acceleration or braking and the mitigations in place to manage
each.

### Accelerator pedal

Faults in the accelerator pedal sensors or in the interpretation of them
could cause unintended torque requests to be sent from the VCM to the
inverter.

#### Too low/high supply voltage to accelerator sensor

**Monitored:** VCM supervisor and main application.

**Action:** The supervisor asks the main application for a controlled open, and cuts
safe power if that does not happen in time. See [[Supervisor firmware#stopping]].

#### Bad accelerator pedal sensor

**Monitored:** Dual independent sensor channels monitored by VCM supervisor
and main application.

**Action:** The supervisor asks the main application for a controlled open, and cuts
safe power if that does not happen in time. See [[Supervisor firmware#stopping]].

#### VCM main application reads wrong accelerator position

**Monitored:** VCM supervisor application compares accelerator sensor input
with torque request.

**Action:** The supervisor asks the main application for a controlled open, and cuts
safe power if that does not happen in time. See [[Supervisor firmware#stopping]].

### VCM main application faults

There can be many faults in the main application; most are caught by the
torque request supervision.

#### Torque request while braking

**Monitored:** VCM supervisor application.

**Action:** The supervisor asks the main application for a controlled open, and cuts
safe power if that does not happen in time. See [[Supervisor firmware#stopping]].

### Inverter faults

Since the inverter is an unmodified commercial part, that has been shown
to be very reliable, it is generally considered to be safe. There is some
supervision regardless.

# Access to high voltage

This error case is mainly relevant when servicing the drivetrain
components. The [[#interlock|HV interlock loop]] opens the contactors when
someone unplugs the MSD or a unit in the loop. It does not cover the inverter
or the Mitsubishi OBC/DC-DC. Opening either of those does not open the
contactors, so pull the MSD first. The [[inverter#interlock|inverter]] joins
the loop if measuring it finds an interlock circuit.
