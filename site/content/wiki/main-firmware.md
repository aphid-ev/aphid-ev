---
title: VCM main firmware
category: Firmware
tags: [vcm, software]
created: 2024-05-25
---

The firmware that runs on the main microcontroller of the [[vcm]].

The binary is in
[`ecus/vcm/firmware/main`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/vcm/firmware/main). Its
behaviour is in `crates/vcm-control`, built as [[firmware]] describes. The binary supports
revision A of the board and has not run on one. It loads its [[parameters]] from the FRAM.

# Modules

The application is one [[firmware#step|step function]] made of these
parts. All of them exist in `crates/vcm-control`, except the charge state.

| Part | Does | Specified under |
| --- | --- | --- |
| Driver inputs | Turns the accelerator signals into a pedal position with the pedal calibration, and checks the brake and gear lever switch pairs | [[accelerator]] |
| Heartbeats | Tracks whether the inverter, each BMS and the supervisor still send valid messages | [[safety#fault-reactions]] |
| Vehicle state | Off, on, ready, drive, charge and fault, with wake and sleep | [[vcm#operating-states]] |
| Contactors | Runs the closing and opening sequences through the BMS controllers and the supervisor | [[contactors#states]] |
| Proximity pilot | Tells whether a charge cable is plugged in | [[#charge-cable]] |
| Direction | Steps between R, N and D | [[direction#shifting]] |
| Torque | Turns the pedal position into the torque request, inside the BMS current limits | [[#torque]] |
| Odometer | Adds up the distance and keeps the reading in the FRAM | [[#odometer]] |
| Fault log | Keeps the last 128 faults in the FRAM | [[#fault-log]] |
| Outputs | Stop and reverse lamps, the EV and fan relays, DCDC EN | [[#outputs]] |
| Shutdown | Opens the contactors and switches the EV relay off before a reset for an update | [[bootloader#reset-request]] |
| Service mode | Keeps the contactors open while the inverter or the supervisor is reached from the service socket | [[#service-mode]] |
| Faults | Latches each fault and picks the reaction | [[safety#fault-reactions]] |
| Fault reports | Tells the other nodes which faults are latched | [[#fault-reports]] |
| Live data | Tells the manager what the VCM reads, decides and sets | [[#live-data]] |

Charging adds these parts, which are planned:

- The inlet lock, the status LEDs and the current rating of the cable, see [[obc#inlet]].
- The current request to the OBC and the end of the charge, see [[bms#charge-stop]].
- The balancing target, and the checks that end the balancing, see [[bms#balancing-end]].

# Pedal calibration {#pedal-calibration}

The rest and full positions of the pedal are parameters of the main
application, as shares of the sensor supply on ACCEL 1. The supervisor has no
parameters and takes the pedal as released below a fixed level; see
[[Supervisor firmware#fixed-limits]]. The main application refuses a calibration whose rest position is above that level.
A host test checks that no accepted calibration and torque map makes the
supervisor trip.

The position is zero at rest and one at full, in proportion between them. It is
calculated from ACCEL 1 and from the supply minus ACCEL 2, and the lower of the
two counts. The main application then never sees more pedal than the supervisor
sees on ACCEL 1.

There is no position while the signals or the supply are outside the limits
under [[Supervisor firmware#faults]], from the first such reading. After 100 ms it
is a fault, and the main application makes a
[[safety#fault-reactions|controlled open]]. The supervisor finds the same fault, and
[[Supervisor firmware#stopping|waits]] until the main application has stopped.

A new rest position is taken from the pedal only on [[parameters#commands|request]], and only while
the [[accelerator#home-switch|home switch]] is closed. The main application never learns it by itself,
because that would hide a lever that has moved on the sensor shaft.

The full position is also only taken on request, and only while the home switch is open. It is stored 1 % of the
supply below the measured one, which is 1.2° of the lever. The pedal then gives full torque also when the driver
presses it a little less hard, or when the cable has stretched. The 1 % is a proposal until the pedal is built. The
measurement uses the lower of the two signals, like the position.

The VCM cannot tell a pedal at the floor from one that is partly pressed. A full position that was measured too low gives
full torque for a smaller movement of the pedal. The lower bound of 50 % of the supply limits this, and a lower
measurement is refused. [[#tuning]] has the steps for both positions.

# Torque {#torque}

The VCM asks the inverter for torque only in [[vcm#operating-states|drive]]. The motor
torques below are at the motor shaft. The driving values are parameters, listed under
[[#driving-parameters]], so that they can be changed while testing the car.

The figures in m/s² are estimates. They assume 1000 kg, second gear with a total ratio of 9:1
and a tyre radius of 0.32 m. None of the three has been measured.

## Pedal map {#pedal-map}

| Pedal travel | Torque |
| --- | --- |
| Released | Regeneration of 25 Nm, about 0.7 m/s² |
| 0 to 15 % | The regeneration falls evenly to zero |
| 15 % | Zero, the car coasts |
| 15 to 100 % | Driving torque, from zero to the maximum |

The driving torque is progressive. With `t` as the part of the travel from 15 to 100 %, from 0
to 1, and `p` as the shape parameter:

```
torque = maximum * ((1 - p) * t + p * t²)
```

`p` = 0 gives a linear map. With the default of 0.4, half pedal gives 32 % of the maximum.

The maximum is 150 Nm forward and 75 Nm in reverse. The car does not creep.

The position where the driving torque starts has to be at or above the
[[Supervisor firmware#torque|released limit]] of the supervisor, 20 % of the supply on ACCEL 1. The main
application refuses a calibration and a map that break this rule.

The pedal counts as released while its [[accelerator#home-switch|home switch]] is closed, whatever
the two signals say.

## Speed limit {#speed-limit}

| Direction | The driving torque starts to fall | It is zero |
| --- | --- | --- |
| Forward | 90 km/h | 100 km/h |
| Reverse | 15 km/h | 20 km/h |

The speed limit does not reduce the regeneration. It does not act while the car rolls against the
selected direction, where driving torque slows the car down.

## Speed of the car {#car-speed}

The VCM calculates the speed from the motor speed:

```
speed = motor speed / (gear ratio * final drive ratio) * tyre circumference
```

The three values are parameters, so a change of tyres or of the gear that the gearbox is locked in
changes one number. The circumference is the distance that the car rolls in one turn of the wheel.
Measure it with the car on its wheels, because a loaded tyre is smaller than its size says. Compare
the speed with GPS after each change.

With the defaults the motor turns 75 rpm per km/h. In third gear it is about 46 rpm. A gear ratio
that is set too high shows a speed that is too low, and the speed limit then acts too late.

Change the maximum torque and the regeneration with the gear. Third gear gives about 40 % less force
at the wheels for the same motor torque.

## Odometer {#odometer}

The VCM adds up the distance from the speed of the car, in both directions. Without a valid motor
speed it adds nothing. The [[display]] shows the reading.

The reading is stored in the FRAM each time it changes by a metre. FRAM does not wear out
from frequent writes the way flash does. It holds two copies, in the format under
[[parameters#stored-values]], so a loss of power during a write loses that metre at most. A new FRAM
starts from zero.

When the FRAM does not answer at start, or neither copy is valid, the reading is unknown. The VCM
then stores nothing, because counting from zero would write over the real reading after one
failed read. The car drives as usual, and the display shows no odometer.

The service tool can write the reading in whole kilometres, up to 999,999 km, for example to carry on
from the old speedometer. The VCM refuses the write while the car moves or its speed is not known.
Turn the key to RUN first, because the inverter has to send its speed. The reading is stored at once
and needs no save. This is also how an unknown reading is replaced.

The VCM does not send the reading to the display yet. That comes with the vehicle and the trip
status under [[display#can]].

## Regeneration {#regeneration}

- With a brake switch closed the regeneration is 40 Nm, about 1.1 m/s², whatever the position of
  the pedal.
- The regeneration falls evenly from its full value at 10 km/h to zero at 5 km/h. Below that the
  motor could push the car backwards.
- The regeneration is zero while the car rolls against the selected direction. It would
  accelerate the car there.

## Time filter {#torque-filter}

The torque request follows the map through a first-order filter with two time constants:

- Torque that grows, in either direction, has a time constant of 170 ms. It reaches 95 % after
  about 0.5 s. This spares the gearbox when the play in the gears is taken up.
- Torque that falls towards zero has a time constant of 50 ms. From 200 Nm it is below 10 Nm after
  150 ms. The supervisor trips after 200 ms.
- From driving to regeneration, or back, the torque first falls towards zero with the short
  constant. Below 2 Nm it counts as zero, and then it grows with the long one.

The filter never delays these rules:

- With a brake switch closed the driving torque is zero in the same step.
- Outside drive the torque is zero in the same step. The same holds without a valid pedal signal,
  motor speed or battery limit.
- Regeneration is never above the value for a closed brake switch at the present speed, so it is
  zero in the same step when the car stops.

## Battery limits {#battery-limits}

The torque keeps the current within the lower [[bms#current-limits|limit]] of the two packs. `V` is
the DC-link voltage from the inverter and `ω` the motor speed in rad/s:

| Torque | Limit |
| --- | --- |
| Driving | 0.80 * (discharge limit - 5 A) * `V` / `ω` |
| Regeneration | charge limit * `V` / `ω` |

The factor of 0.80 is the lowest efficiency of the motor and the inverter that is expected, and
the 5 A are for the DC-DC converter. Both are proposals, to be checked in the car. The limit applies
after the filter, so that a limit that falls acts at once. A discharge limit of 5 A or less gives
no driving torque at any speed, and a charge limit of zero no regeneration. A full battery has
a charge limit of zero.

# Driver input faults {#input-faults}

The car can be driven home with one of these faults. They are recorded, and they refuse neither
ready mode nor the next close of the contactors.

| Fault | Reaction |
| --- | --- |
| The brake switches disagree for 1 s while the EV relay is on | The brake counts as applied when either switch is closed, with or without the fault. A switch that sticks closed therefore gives no driving torque until it is repaired. |
| A pair of gear lever switches gives a reading that is not possible for 100 ms | The selected direction stays and the lever is ignored. It counts again when both pairs are right and the lever is at rest. The key still turns the car off. |

Brake switch 2 has its feed behind the EV relay, so the two are not compared while the relay is off.

## Home switch of the pedal {#home-switch}

The main application compares the [[accelerator#home-switch|home switch]] with ACCEL 1. It records a
fault when they contradict each other for **1 s**. The car keeps driving, but the next close of the
contactors is refused. The torque does not wait for the fault, because a closed switch always
counts as a released pedal.

| Switch | ACCEL 1 | Possible causes |
| --- | --- | --- |
| Closed | At or above the released limit, 20 % of the supply | The lever has moved on the sensor shaft, the two signals are shorted together, or the wire of the switch is shorted to ground |
| Open | At the stored rest position, or less than 0.5 % of the supply above it | The wire of the switch is broken |

The 0.5 % are 0.6° of the lever. The switch opens after 1° or more, so a pedal that is pressed a
little is no fault. Both values are proposals until the pedal is built.

# Fault reports {#fault-reports}

The VCM sends its latched faults on [[Aphid-CAN#messages|Aphid-CAN]], for the [[display]] and the
service tool. Neither of them shows the faults yet. Each message has one fault, and the VCM goes
through them in turn, one every **200 ms**. With no fault the message says so, so a VCM without
faults differs from one that does not send.

A message has:

- The code of the fault. A code keeps its meaning in every version of the firmware.
- What it means for the driver, see the table below. An older display can therefore still warn about
  a fault that it does not know.
- For a trip, a block or an open request of a [[bms|BMS]], which BMS it was and the first reason that it
  gave. If both have a reason, each has a message of its own.
- The number of messages in a turn, and which one of them this is. When a new fault makes the number
  larger, the VCM starts again from the first.

| For the driver | Reactions under [[safety#fault-reactions]] |
| --- | --- |
| The car stops, or does not start | Immediate open, controlled open, no close |
| The car keeps driving, but does not start again after the key has been off | Recorded, and the next close is refused |
| The car drives and starts as usual, and needs a repair | Recorded, and the next close is not refused |

[[faults|Fault codes]] lists all faults, each with its code, a name, a description and probable causes. The
faults of the [[Supervisor firmware#faults|supervisor]] have codes of their own, and the main application
reports them. It cannot do that when the main MCU has reset while safe power was on. The supervisor then
[[firmware#sequence|accepts no message]] from it until the next key cycle, and the report is that the
supervisor is lost.

# Fault log {#fault-log}

A latched fault is gone after the next key cycle. The VCM therefore also stores each one in its FRAM
when it latches. An entry has:

- The code of the fault. For a trip, a block or an open request of a BMS it also has which BMS it was
  and the reason.
- The number of the wake, and the time since that wake.
- The odometer and the speed of the car, or that they were not known.

The number of the wake goes up by one each time the main MCU starts, also after a reset or new
firmware. Two entries with different numbers and no key cycle between them therefore show that the
MCU has reset. The VCM has no clock, so an entry has no date.

Each fault is stored once in a wake. When both BMS controllers give a reason for the same fault, each
has an entry. When several faults latch at once, the VCM stores one in each step of 10 ms.

The log holds 128 entries, and a new one then replaces the oldest. [[parameters#read-log]] describes how
the service tool reads and clears it. The manager cannot do that yet.

The log does not change what the car does about a fault. When the FRAM does not answer, the entry is
lost. A fault that also takes the supply from the VCM may not be stored.

# Live data {#live-data}

The VCM sends its inputs, its outputs and its internal values on [[Aphid-CAN#messages|Aphid-CAN]], for a
page in the manager. The manager does not show them yet. No other unit uses them, and nothing turns them
on or off. [[Aphid-CAN#layouts]] has every field of them.

| Message | Period | Content |
| --- | --- | --- |
| State | 100 ms | The 13 switch inputs, the output pins, the [[vcm#operating-states|operating state]], the selected direction and the step of the [[contactors#states|contactor sequence]] |
| Motion | 50 ms | The speed of the motor, the speed of the car and the torque request |
| Accelerator | 100 ms | Both signals and the supply in volts at the sensor, and the pedal position |
| Supervisor | 100 ms | The same three voltages as the [[Supervisor firmware|supervisor]] measures them, its state, the interlock, and whether it switches safe power on |
| Voltages | 200 ms | The protected 12 V supply, safe power, and the proximity pilot at the MCU |
| Loads | 200 ms | The [[VCM electrical#current-sense|current]] of the stop lamps, the reverse lamp, the EV relay and the fan relay, or that the switch has an overload |

- **Switch inputs.** The message has the level at the MCU, before the firmware filters it.
- **Unknown values.** The message says when the VCM does not know a value. The speed is unknown
  while the inverter is silent, and the pedal position while the signals are not plausible. The
  current of an output is unknown while the output is off.
- **Inverter.** The speed of the motor comes from a field that is not verified, see [[EV-CAN]].
- **Place on the bus.** In each step of 10 ms the VCM sends the contactor command first. After it comes
  at most one message of live data or fault status. The next command therefore waits for no more
  messages than it did without the live data.

# Charge cable {#charge-cable}

The car must not drive away with the charge cable plugged in. The VCM reads the
[[VCM electrical#pp|proximity pilot]], and refuses D and R while there is a cable.

- **Seen.** A cable counts from the first reading below 2.1 V. It counts as removed when the
  readings have been above that for **500 ms**. A contact that flickers therefore counts as a
  cable.
- **While driving.** A cable that is seen in D or R changes neither the direction nor the
  torque. A wire that is shorted to ground reads the same as a cable, and would otherwise stop the
  car on the road. The next step into D or R is refused, so the car can then not be driven until
  the wire is repaired.
- **Contactors.** They close with the key in RUN as usual, and no fault is latched.
- **Not found.** A broken PP wire reads as no cable. The car can then drive with the cable
  plugged in.

# Outputs {#outputs}

| Output | On |
| --- | --- |
| Stop lamps | While a brake switch is closed, and while the car slows down by more than 0.7 m/s² with regeneration, see [[#stop-lamps]]. |
| Reverse lamp | While R is the selected direction. Moving the lever is not enough. |
| EV relay, with the coolant pump | From wake. After the key is turned off it stays on until the contactors are open and `V_out` of both packs is below 20 V, but at most 10 s after they opened. The [[#service-mode|service mode]] has its own rule. |
| DCDC EN | While the contactors are closed and no controlled open has begun. |
| Fan relay | Above 55 °C in the motor or the inverter, until both are below 45 °C. Also while a temperature is unknown. |

- **Fan.** The scale of the temperatures from the inverter is not verified, see [[EV-CAN]]. Until it
  is, the fan follows the EV relay.
- **Sleep.** The VCM holds its own supply as long as the EV relay, and during a job of the
  [[#service-mode|service mode]]. If it slept with the DC link still
  charged, a key turned on soon after would give a fault for a welded contactor.
- **Inverter.** The inverter goes silent when the EV relay opens. It is tracked again from its first
  message after the relay has closed.
- Every output is off once the EV relay is. During the shutdown before a
  [[bootloader#reset-request|reset for an update]] the VCM still holds its own supply.
- **Overload.** The VCM reads the [[VCM electrical#current-sense|current]] of the stop lamps, the
  reverse lamp, the EV relay and the fan relay. An overload gives no warning and no reaction,
  because the switch protects itself. It is in the [[#live-data|live data]].
- The outputs while charging are not decided here.

## Stop lamps {#stop-lamps}

Without the brake pedal, the lamps come on when both of these hold:

- The car slows down by more than the limit. The VCM takes the deceleration from the change of the
  [[#car-speed|speed]] over 0.3 s.
- The torque that is requested from the inverter is a regeneration of more than 5 Nm.

The limit is 0.7 m/s². The lamps go off below it, or when the regeneration ends. They come on
0.1 m/s² above it, so that they do not flicker.

The deceleration is that of the car, so it is right with any load. The regeneration parameters have
no part in the rule. When a full battery takes little regeneration, the car slows down less and the
lamps stay off.

The deceleration also has the air resistance and the slope of the road in it. A slope of 5 % gives
0.5 m/s². The lamps therefore come on earlier uphill and later downhill, as the car really slows
down. The second condition keeps them off while the car only coasts.

UN Regulation 13-H requires that the lamps go off at the latest when the deceleration from
regeneration has fallen below 0.7 m/s², according to
[a UN working document](https://digitallibrary.un.org/record/663663/files/%5BE_%5DECE_TRANS_WP.29_GRRF_2009_14_Rev.1-EN.pdf).
The current text of the regulation has not been read, and SFRO has not been asked. Check both
before the inspection.

# Service mode {#service-mode}

The [[Aphid-CAN#service-socket|service socket]] is on Aphid-CAN, while the inverter and the supervisor are on
EV-CAN. In the service mode the main MCU works as a gateway for two jobs. Only these frames pass:

| Job | From Aphid-CAN to EV-CAN | From EV-CAN to Aphid-CAN |
| --- | --- | --- |
| Diagnostics of the inverter, for the resolver offset | `0x784` | `0x78C` |
| [[bootloader#update|Update]] of the supervisor | `0x7B4`, `0x7D4`, `0x7E4`, `0x7F4` | `0x7EF`, `0x7FF` |

The torque request `0x1D4` is not among them, so a service tool cannot make the motor turn. Only the
frames of the job that runs pass.

**Start.** The first frame of a job starts the service mode, in the On, Off and Fault states. The
contactors open with the [[contactors#opening|controlled sequence]]. The gateway opens when all
contactors are open and the main MCU measures less than 2 V on SAFE PWR. Frames that come before that
are dropped, and the service tool repeats them. In Ready, Drive and Charge a frame starts nothing and
has no effect later.

**Queue.** The manager sends each block of an update without gaps: one **Program block** and up to
256 **Block data** frames. Then it waits for the answer. EV-CAN can be busier than Aphid-CAN, so the
gateway has a queue for the 257 frames of the largest block. If one frame is lost, the
supervisor refuses the block and the update has to be run again.

**While it runs.** The torque request is zero. START and the gear lever do nothing, and a charge does
not start. The VCM holds its own supply, also with the key off.

- For the inverter the EV relay is on.
- For the supervisor the relay goes off when the DC link is discharged, so the inverter and the charger
  stay out of the update. The supervisor then is the only unit that
  [[VCM electrical#can|acknowledges]] the frames on EV-CAN.

**End.** The job ends when the service tool has sent no frame for it for 5 s. A job of the other kind
can start then. The contactors stay open until the key has been off, so they do not close while
someone works on the car.

**Faults.** The silence of the supervisor is no fault while its update runs. When the job has ended, the
supervisor has 1 s to send its first message. A latched fault does not stop a job, and the job needs
nothing from the serial link. SAFE PWR that reads as on is a fault, and it closes the gateway.

# Driving parameters {#driving-parameters}

Every value is a parameter of the main application. The defaults are there to start testing
with. The bounds keep every accepted setting inside the fixed limits of
the [[Supervisor firmware#torque|supervisor]].

| Parameter | Default | Bounds |
| --- | --- | --- |
| Maximum torque forward | 150 Nm | 0 to 200 Nm |
| Maximum torque in reverse | 75 Nm | 0 to 200 Nm |
| Travel where the driving torque starts | 15 % | 10 to 30 % |
| Shape of the pedal map | 0.4 | 0 to 1 |
| Regeneration, pedal released | 25 Nm | 0 to 60 Nm |
| Regeneration, brake applied | 40 Nm | 0 to 60 Nm, at least the one above |
| Regeneration at full value from | 10 km/h | 5 to 20 km/h |
| Regeneration is zero below | 5 km/h | 3 to 10 km/h, below the one above, and at least 200 rpm at the motor |
| Speed limit forward, start and end | 90 and 100 km/h | 10 to 120 km/h, start below end |
| Speed limit in reverse, start and end | 15 and 20 km/h | 5 to 30 km/h, start below end |
| Speed below which the car counts as stopped, see [[direction#shifting]] | 3 km/h | 1 to 5 km/h, and at most 400 rpm at the motor |
| Gear ratio | 2.06 for second gear, not checked | 0.50 to 4.00 |
| Final drive ratio | 4.375, not checked | 3.000 to 6.000 |
| Tyre circumference | 2000 mm, not measured | 1500 to 2500 mm |
| Time constant, growing torque | 170 ms | 50 to 1000 ms |
| Time constant, falling torque | 50 ms | 10 to 50 ms |
| Lowest efficiency | 80 % | 50 to 95 % |
| Current of the DC-DC converter | 5 A | 0 to 20 A |
| Deceleration below which the stop lamps are off | 0.7 m/s² | 0.3 to 1.2 m/s² |
| Time over which the deceleration is measured | 0.3 s | 0.1 to 1 s |
| Fan on and off | 55 and 45 °C | 30 to 70 °C, off below on |
| Time before the brake switches disagree | 1 s | 0.2 to 5 s |
| Pedal at rest, share of the supply on ACCEL 1 | 13.6 %, from the planned [[accelerator#angles|mount]] | 5 to 20 % |
| Pedal at full, share of the supply on ACCEL 1 | 82.8 %, from the planned mount | 50 to 95 % |

## Change the parameters {#tuning}

Connect the service tool to Aphid-CAN. A passenger can change most parameters while someone else
drives. The new value is used from the next step of the application, and more torque still comes
through the time constant for growing torque. A host test changes random parameters in a
simulated car that drives, and the supervisor never trips.

A new value is lost when the VCM sleeps, unless it is saved. After a change that makes the car
hard to drive, stop, turn the key off and wait 15 s. The VCM then starts with the saved
values.

The two pedal positions and the restore of the defaults need open contactors, because the pedal
has to be at the floor for its full position. A healthy car closes its contactors with the key in
RUN, so use the [[safety#interlock|emergency switch]]:

1. Press the emergency switch and turn the key to RUN. The VCM is awake, and the contactors stay
   open.
2. Leave the pedal alone and measure its rest position.
3. Press the pedal to the floor and hold it there while you measure its full position. A pedal that is only partly
   pressed gives a wrong value.
4. Save the parameters.
5. Turn the key off and wait 15 s. Then release the emergency switch.

These rules are not parameters, because they protect against unintended torque: no driving torque
with a brake switch closed, no torque outside drive, and zero torque without a valid pedal signal,
motor speed or battery limit.
