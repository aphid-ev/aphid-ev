---
title: VCM electrical design
category: Electronics
tags: [vcm, hardware, electronics, safety]
created: 2026-12-11
---

This page describes the circuit behind every pin of the [[vcm|DIY VCM]] and
the parts chosen for it. The pinout is under [[vcm#io]] and the design
targets are on the [[VCM requirements]] page.

# Parts {#parts}

| Function | Part | Count |
| --- | --- | --- |
| Main MCU | STM32G491RET6, LQFP64 | 1 |
| Supervisor MCU | STM32G431CBT6, LQFP48 | 1 |
| CAN transceiver | NXP TJA1042T/3 | 3 |
| CAN bus protection | NUP2105L | 2 |
| CAN common-mode choke | TDK ACT1210D-101-2P-TL00 | 2 |
| Reverse-battery FET | Vishay SQD50P06-15L | 1 |
| Supply TVS diode | SMBJ20A | 1 |
| 5 V buck converter | TI LMR51610, 400 kHz PFM version | 1 |
| 3.3 V regulator | TI TLV75533 | 2 |
| Accelerator 5 V supply | TI TPS7B4255-Q1 | 1 |
| High-side switch | ST VNQ7050AJ, four channels of 50 mΩ | 2 |
| Inlet lock H-bridge | TI DRV8876 | 1 |
| FRAM | Infineon FM25V02A-GTR | 1 |

The supervisor MCU, the CAN transceiver, the bus protection and the 3.3 V
regulator are the parts of the [[can-usb]]. The main MCU is the
part of the [[bms]] controllers, so the two share one flash layout.

Every logic input of the switches and the H-bridge accepts 3.3 V levels, so the
MCUs drive them without level shifters.

# Power supply {#power}

B+ is the only supply. It is always live behind a 10 A fuse. The two B+
pins join into one net at the header.

- A P-channel FET in the B+ feed blocks a reversed battery. It sits ahead
  of everything else, because the high-side switches conduct backwards
  through their body diodes. The FET is an SQD50P06-15L, rated for 60 V,
  with 15.5 mΩ at 10 V of gate drive. A 15 V Zener diode from source to
  gate limits the gate voltage when the supply rises.
- A TVS diode after the FET clamps the supply below 40 V. That is the
  limit of the high-side switches and the H-bridge. The SMBJ20A stands off
  20 V and clamps at 32.4 V. It conducts from 22 V, so the VCM does not
  tolerate a 24 V jump start.
- The LMR51610 makes 5 V from the protected supply. It accepts 4 to 65 V.
- Each MCU has its own TLV75533 on the 5 V rail, so a fault in one 3.3 V
  supply does not stop the other MCU.
- The 5 V rail also feeds the CAN transceivers.

The VCM has no protection against a short in the high-side switch of the
LMR51610. That fault puts the protected supply on the 5 V rail. The
TLV75533s, the CAN transceivers and the accelerator sensor are not rated
for it, so one fault can stop both MCUs and leave any output on or off.
The car relies on the BMS for this fault. Each BMS opens its contactors
when it has no valid command from the VCM for 100 ms, see
[[contactors#bms-rules]].

The buck converter is off while the VCM sleeps. Three signals are ORed
through diodes onto its enable pin: IGN, a wake pulse from the PP circuit,
and a keep-alive output of the main MCU. The key or a cable starts the
converter, and the main MCU then holds it on until it has finished shutting
down.

- IGN reaches the enable pin through a divider. The converter starts when
  IGN is above about 5 V and stops when IGN is below about 3 V.
- The PP circuit sends a pulse when a cable is plugged in. It sends no
  level while the cable stays in. The VCM goes back to sleep after a charge
  with the cable still connected, and a level would hold the converter on.
  The circuit is under [[#pp]].
- With the key off and no cable, only the keep-alive output holds the
  converter on. A 1 µF capacitor on the enable pin holds it for about 90 ms
  after that output goes high-impedance. The bootloader drives the output
  high when it starts, or the VCM would switch off during a firmware update.
  It leaves the output high when it starts the application.
- IGN comes from the Beetle's own wiring, on a different fuse than B+. With
  the B+ fuse blown and the key on, the enable pin sits above the
  converter's input. The converter allows 0.3 V above its input. The
  divider's 220 kΩ limits the current into the pin to about 50 µA.

The main MCU measures the protected supply through a divider of 1 MΩ and
100 kΩ. The divider is sized for the clamp voltage of the TVS diode, so the
ADC pin stays below 3.3 V without a clamp of its own.

## Sleep current

With the buck converter off, both MCUs and the CAN transceivers are
unpowered. The parts that stay on B+ draw their
standby current:

| Part | Standby current |
| --- | --- |
| LMR51610 | 0.8 µA typical, 3 µA maximum |
| VNQ7050AJ, two | 0.5 µA maximum each |
| DRV8876 | 0.75 µA typical |
| TPS7B4255-Q1 | 3.25 µA maximum |
| B+ divider | 11 µA at 12 V |

That is about 20 µA from B+. Four switch inputs can carry 12 V while the
car sleeps, and their dividers then draw another 0.26 mA from the fuses
that feed the switches; see [[#switch-inputs]]. The total is
about 0.28 mA, against a requirement of 0.5 mA. The PP circuit draws
another 60 µA while a cable is plugged in.

# Inputs {#inputs}

Every pin has a small capacitor to ground at the header. A series resistor
sits between the pin and anything that reaches an MCU. Where both MCUs read
a signal, each has its own series resistor from the protected node, so an
unpowered or failed MCU cannot pull the signal away from the other.

| Signals | Circuit | Main MCU | Supervisor MCU |
| --- | --- | --- | --- |
| IGN, CRANK, D1, D2, R1, R2, PARK BRK | Pull-down, divider, clamp, filter | Digital input | |
| BRAKE 1, BRAKE 2, INTLK | Pull-down, divider, clamp, filter | Digital input | Digital input |
| LOCK FB, CHG STOP | Pull-up, series resistor, filter, clamp | Digital input | |
| ACCEL HOME | Pull-up, series resistor, filter, clamp | Digital input | Digital input |
| ACCEL 1, ACCEL 2 | Divider with pull-down, filter, clamp | Two ADC inputs | Two ADC inputs |
| ACCEL 5V | Divider, filter, clamp | ADC input | ADC input |
| PP | Pull-up for measuring, wake circuit | ADC input | |
| B+ | Divider | ADC input | |

LOCK FB and CHG STOP are switches to INLET GND and ACCEL HOME is a switch to
ACCEL GND, so they have pull-ups instead of pull-downs; see [[#inlet-switches]]
and [[#accel-home]].

## 12 V switch inputs {#switch-inputs}

The ten switch inputs have no input chip. Each header pin has a 10 nF,
100 V capacitor to ground and a 4.7 kΩ pull-down. The pull-down puts
2.6 mA through a closed switch at 12 V, which keeps the contacts clean. It
dissipates 44 mW at 14.4 V, so a 0603 resistor is large enough.

From the header pin, each MCU that reads the input has its own circuit:

1. A divider of 220 kΩ over 150 kΩ. It scales the input by 0.41.
2. A 10 nF capacitor at the MCU pin. With the divider it has a time
   constant of 0.9 ms.
3. A BAV99 that clamps the pin to ground and to the 3.3 V rail of the MCU
   that reads it.

The pin reads high when the header pin is above 5.7 V and low when it is
below 2.4 V. The MCU pin has its own Schmitt trigger.

A divider that kept 18 V below 3.3 V would read high only above 12.6 V, so
this divider is steeper and the clamp conducts whenever the input is high.
The clamp holds the pin at about 3.9 V, which is above the 3.3 V rail, so
the pin has to be 5 V tolerant. The clamp carries about 11 µA at 12 V and
0.1 mA at the 32.4 V of the TVS diode.

The clamp is a BAV99 and not the BAT54S of the PP input. One
microampere of leakage moves the pin by 0.09 V through the divider. A
Schottky diode leaks several microamperes when it is hot, and a silicon
diode leaks far less.

IGN also goes to the divider on the enable pin of the buck converter; see
[[#power]].

### Inputs that are live while the car sleeps

Four inputs can carry 12 V while the VCM sleeps, because their feeds are on
always-on fuses; see [[LV system#primary-distribution]]. D2 and R2 are the
normally closed switches of the gear lever. INTLK is high while the
interlock loop is closed. PARK BRK is high while its switch is closed.

A 4.7 kΩ pull-down on each of the four would draw about 10 mA from the
battery all the time. The pull-down therefore returns to ground through an
N-channel FET with its gate on the 5 V rail. The rail is off while the VCM
sleeps, so the pull-down draws nothing then.

Every switch input except IGN and CRANK has this FET, which makes eight.
The other four are low while the car sleeps and do not need it today. With
the FET, any of the eight can change between a normally open and a
normally closed switch without a change to the board. A pressed brake
pedal also draws nothing from BRAKE 1 while the car sleeps. IGN and CRANK
are high only while the key is on, and the key wakes the VCM.

Each input has its own 2N7002 in SOT-23. If the inputs shared one and it failed open,
the pull-downs would join the inputs to each other, and a live input would
hold INTLK high with the loop open.

The dividers stay connected. Each one draws 52 µA from an input at 12 V
while the VCM sleeps. The current flows through the clamp into the
unpowered 3.3 V rail. INTLK has two dividers, so the four inputs draw
0.26 mA together. An input that changes to a normally closed switch on an
always-on feed adds 52 µA for each MCU that reads it.

### Inputs that both MCUs read

BRAKE 1, BRAKE 2 and INTLK go to both MCUs. Each MCU has its own divider,
capacitor and clamp, and each clamp goes to the rail of its own MCU, for
the reason given under the accelerator signals.

The two MCUs share the header capacitor, the pull-down and its FET. No
fault in one of those parts drives the input high. If the FET fails open,
the dividers still pull an open input low. A low INTLK reads as an open
loop, and a low brake input reads as a released brake on one of the two
channels.

## Accelerator signals (ACCEL 1 and ACCEL 2) {#accelerator}

Each MCU reads the two accelerator channels on two different ADCs. Each
header pin has a 10 nF capacitor to ground. From there, each MCU has its
own circuit for each channel:

1. A divider of 22 kΩ over 33 kΩ, both 1 %. It scales the signal by 0.6,
   so the sensor's 0.5 to 4.5 V reads as 0.30 to 2.70 V.
2. A 100 nF capacitor at the ADC pin. With the divider it filters at about
   120 Hz.
3. A BAV99 that clamps the ADC pin to ground and to the 3.3 V rail of the
   MCU that reads it.

The clamp is a BAV99 and not a BAT54S. A hot Schottky diode leaks several
microamperes, and the leakage shifts all four readings of ACCEL 1 and
ACCEL 2 the same way, which the checks between the channels and between
the MCUs do not see. JSCJ's typical curve for the BAT54SW gives about
11 µA at 100 °C, which is 0.24 V on the sensor's scale through the divider
if nothing cancels it. The curve for the BAV99W gives about 0.2 µA. The
signal stays below 2.7 V at the pin, so the clamp only conducts in a fault.
It then holds the pin at about 4.0 V, and the six pins are 5 V tolerant.

The lower resistor of the divider is also the pull-down. An open wire reads
0 V, which is below the sensor's 0.5 V minimum; see [[accelerator]]. A
signal wire shorted to the battery puts about 1.3 mA through each clamp at
the 32.4 V of the TVS diode.

The clamp of a supervisor channel goes to the supervisor's rail and never to the
main MCU's. A pin that is clamped to the other MCU's rail gets 3.3 V while
its own MCU has no supply.

The two dividers load each sensor output with 27.5 kΩ. The sensor's
datasheet gives no load limit. Revision A has to show that the signal does
not change when the VCM is connected.

## Accelerator supply (ACCEL 5V)

The TPS7B4255-Q1 is a tracking regulator. It is fed from the protected B+
supply and copies the 5 V rail to the ACCEL 5V pin within 5 mV. It supplies
70 mA and the sensor draws 17 mA. A short of the pin to ground or to the
battery does not damage it and does not disturb the 5 V rail. Its output is
rated for 45 V, which is above the clamp voltage of the TVS diode. Its
reference is the 5 V rail, so it goes to standby when the buck converter
stops.

The older TPS7B4250-Q1 is pin-compatible. Its output is rated for 22 V and
its standby current is 15 µA at most.

Both MCUs measure the voltage on the pin, each through its own divider, filter
and clamp. The divider is 33 kΩ over 33 kΩ, both 1 %, a ratio of 0.5, and 5 V reads
as 2.5 V. With 100 nF it filters at about 96 Hz. The pin has no
10 nF capacitor, because the output capacitor of the regulator is on it.

The ADCs of both MCUs use VADC, 3.3 V, as their reference, and the firmware
corrects for its [[firmware#adc|actual value]]. This input
reads full scale at 6.6 V. A short of the pin to the battery reads as 6.6 V, above
the 5.5 V limit of the supervisor's supply check.

## Accelerator home switch (ACCEL HOME) {#accel-home}

The switch closes to ACCEL GND while the pedal is released; see
[[accelerator#home-switch]].

The pin has 10 nF at the header and a pull-up of 1 kΩ from the main MCU's
3.3 V rail through a 1N4148W. A closed switch carries 2.7 mA. The diode keeps a
short of the pin to 12 V out of the 3.3 V rail. It takes about 0.6 V off the
open level, so an open switch reads about 2.7 V. Each MCU reads the pin through its own 10 kΩ, with 100 nF and a BAV99
to its own 3.3 V rail at the MCU pin.

The pedal is released while the car sleeps, so the switch is closed then. The
3.3 V rail is off, and the pull-up draws nothing.

If the main MCU's rail fails, the pin reads low, as with a released pedal.
Accelerating torque is then a fault in the supervisor.

## Inlet switches (LOCK FB and CHG STOP) {#inlet-switches}

Each pin has the circuit of [[#accel-home|ACCEL HOME]], read by the main MCU only.

- LOCK FB is closed while the plug is locked. A broken wire reads as unlocked, so the
  car does not charge.
- CHG STOP is closed while the stop button is pressed. A broken wire reads as not
  pressed, and the charge can then be stopped at the charging point. The button is
  outside the car, so the pin shares an NUP2105L with PP.

## Proximity pilot (PP) {#pp}

The cable has a resistor from PP to earth that gives its current rating.
The pin has 10 nF and one half of an NUP2105L at the header. Two circuits
are on it.

**Wake.** 200 kΩ pulls PP up to the protected B+ supply, so the pin sits at
12 V with no cable and near 0 V with one. A 220 nF capacitor couples the
falling edge through 330 kΩ onto the gate of a BSS84, which has 330 kΩ from
gate to source. The gate gets half of the step. The FET connects B+ to the
`PP_WAKE` input of the power supply until the capacitor has charged and the
gate is back under the FET's threshold, which is 2 V at most. A cable that
stays in holds no level on `PP_WAKE`. It draws 60 µA through the 200 kΩ.

The pulse has to last until the main MCU holds the converter on itself.
The pulse charges the 1 µF capacitor on the enable pin through 220 kΩ, and
the capacitor keeps the converter on for a while after the pulse ends.

| Battery | Pulse | Converter starts after | Converter stays on for |
| --- | --- | --- | --- |
| 12 V | 160 ms | 30 ms | 240 ms |
| 9 V | 120 ms | 45 ms | 140 ms |
| 8 V | 100 ms | 50 ms | 100 ms |

These figures are for a FET at the 2 V limit. The main MCU has to drive its
keep-alive output within the last column, counted from the start of the
converter. That is no tighter than the 90 ms the bootloader has after a
reset; see [[#power]].

At the 32 V clamp of the TVS diode the gate gets 16 V, against a rating of
20 V.

**Measurement.** While the VCM is awake, 1 kΩ from the main MCU's 3.3 V
rail through a 1N4148W also pulls PP up. The main MCU reads the pin
through a 2N7002 with its gate on the 5 V rail, 10 kΩ, 100 nF and a BAT54S.
The FET is off while the VCM sleeps, so the 12 V on an open pin does not
reach the unpowered MCU. While the VCM is awake the FET passes at most
about 3 V, so an open pin reads full scale.

| Cable | Resistor | Voltage at the ADC |
| --- | --- | --- |
| None | Open | Full scale |
| 13 A | 1.5 kΩ | About 1.6 V |
| 20 A | 680 Ω | About 1.1 V |
| 32 A | 220 Ω | About 0.5 V |
| 63 A | 100 Ω | About 0.25 V |

The diode's drop changes with temperature, which moves each voltage by up
to 0.1 V. The steps are further apart than that.

The [[main-firmware#charge-cable|main application]] takes a voltage below **2.1 V** as a
cable. That is 0.4 V above the 13 A cable at its highest. An open pin reads less than 3 V when
the threshold of the 2N7002 is high, and should stay above 2.5 V. Neither voltage has been
measured.

# Outputs {#outputs}

## High-side outputs

The two VNQ7050AJ switch 12 V from the protected supply to the load. Each
channel limits its current to at least 21 A, shuts down when it overheats
and reports its load current on the chip's one sense pin. An enable pin and
two select pins choose which channel the sense pin shows.

| Chip | Channel | Switched by | Sense and fault reset pins |
| --- | --- | --- | --- |
| 1 | STOP | Main MCU | Main MCU |
| 1 | REVERSE | Main MCU | Main MCU |
| 1 | EV CTRL | Main MCU | Main MCU |
| 1 | FAN CTRL | Main MCU | Main MCU |
| 2 | SAFE PWR | Supervisor MCU | Supervisor MCU |
| 2 | DCDC EN | Main MCU | Supervisor MCU |
| 2 | LED RED | Main MCU | Supervisor MCU |
| 2 | LED GRN | Main MCU, timer PWM | Supervisor MCU |

> [!IMPORTANT]
> SAFE PWR feeds the contactor coils, and only the supervisor MCU switches it.
> Its input has a pull-down, so the output is off while the supervisor is in
> reset or unpowered. The main MCU has three inputs on the same chip, for
> DCDC EN and the two inlet LEDs, and no access to the chip's sense or
> fault reset pins. A fault that shuts down the shared chip removes safe
> power. The contactors then open, which is the safe state.

DCDC EN and the inlet LEDs draw a few milliamperes, which is too little for
the sense pin to measure. They share the supervisor's chip for that reason.
The lamps and the relay coils are on the main MCU's chip, where the main MCU
reads their current.

The supervisor drives both select pins of chip 2, so it can show any of the
four channels on the sense pin. If an LED output later feeds a larger
load, the supervisor can measure its current.

### Circuit of each chip

- The supply pin is on the protected supply with a 100 nF capacitor. The
  ground pin goes straight to ground. ST's diode and resistor in the ground
  pin protect against a reversed battery, and the FET in the B+ feed does
  that here.
- Every logic pin has 15 kΩ in series, which is ST's value. The chip reads
  2.1 V as high, so a 3.3 V output drives it.
- Every switch input has a 100 kΩ pull-down on the MCU side of the series
  resistor. An output is off while its MCU is in reset.
- Every output has a 10 nF, 100 V capacitor to ground at the header.
- No output has the pull-up that the chip needs to detect an open load
  while it is off. The pull-up would light an LED and raise the SAFE PWR
  reading.

### Current sense {#current-sense}

The sense pin sources the load current divided by about 1100. Two 560 Ω
resistors in series take it to ground, and their midpoint goes through
15 kΩ and a 10 nF capacitor to an ADC input. The ADC reads about 0.5 V per
ampere.

- A load of 4 A reads 2.0 V. Above about 4.8 A the sense pin saturates.
- On a fault the sense pin goes to 5 to 6.6 V, which the midpoint halves
  to 2.5 to 3.3 V. The ADC pin needs no clamp, and the firmware takes a
  reading above 2.3 V as a fault.
- An inrush current reads as a fault, so the firmware ignores the sense
  pin for 200 ms after an output switches on. That time is an estimate until
  the inrush is measured on the bench.
- The filter settles in about 1 ms after the select pins change. The firmware
  reads one channel in each step of 10 ms, so each channel every 40 ms.
- The ratio varies by 60 % at 50 mA, so a small load cannot be measured.

### Fault reset

The fault reset pin of a chip sets what its channels do after an overload.
With the pin low, a channel restarts when it has cooled. With the pin high,
a channel stays off until the pin goes low for at least 20 µs. Switching
the input off and on does not restart it.

The pin is common to the four channels of a chip. A pulse that restarts an
LED channel also restarts SAFE PWR, so the supervisor holds the SAFE PWR input
low while it pulses the pin.

The supervisor holds the pin of chip 2 high and never pulses it. After an overload
SAFE PWR therefore stays off until the VCM has slept. With the pin low it would
come back by itself, and the contactors could close again onto the same fault.

The main MCU holds the pin of chip 1 high too. A shorted output then stays off until
the VCM has slept. With the pin low it would switch on into the short again and again,
and the current could blow the 10 A fuse that supplies the whole VCM. The cost is that
one short overload also leaves the stop lamps or the EV relay off until the VCM has slept.

### SAFE PWR

Both MCUs measure the voltage on the SAFE PWR pin. Each has its own divider
of 100 kΩ over 10 kΩ with a 100 nF capacitor. 12 V reads as 1.09 V, and the
32.4 V of the TVS diode reads as 2.95 V, so the ADC pins have no clamps.

When SAFE PWR switches off, a plain coil on it would drive the pin negative.
The chip clamps the pin at about 46 V below the supply and absorbs the
energy that reaches it. It is rated for 30 mJ in a single pulse.

A main contactor with a coil economiser does not drive the pin negative. The
economiser switches at 20 kHz. On the bench, with one DCNEV250-M held closed from
13 V, the supply lead was pulled off. The voltage across the coil terminals
fell to 0 V in about 250 µs and went no lower than about -0.2 V. The
DCNHE250 that replaces it is expected to do the same. A contactor may also have a
plain coil, as the precharge contactor probably does.

The VCM has no clamp of its own on SAFE PWR. SAFE PWR passes through the
[[bms|BMS controller]] of each pack on its way to the coils. On that board a
diode separates each coil from SAFE PWR, and a clamp takes the energy of the
coil, see [[bms#coil-energy]]. No coil can then drive the pin negative.

If a diode on the BMS fails short, the dividers still keep the current out of
each ADC pin below 0.5 mA during the pulse. A pin allows 5 mA.

### Lamps and heat

STOP and REVERSE are designed for LED lamps. ST rates one channel for a
single 27 W bulb, which is less than three 21 W stop lamp bulbs.

A channel has 100 mΩ at most when it is hot. Four channels of one chip at
3 A each dissipate 3.6 W. ST gives 23.5 °C/W for the chip on a four-layer
board, so the chip would be 85 °C above the ambient temperature. That is
the 150 °C limit at 60 °C ambient. The LED lamps and the relay coils draw far
less.

## Relay outputs (EV CTRL and FAN CTRL) {#relay-outputs}

EV CTRL feeds the coils of the EV relay and the pump relay, and FAN CTRL the
coil of the fan relay. The other end of each coil goes to ground through the
relay stud of the [[LV system#rear-distribution|rear EV fuse box]].

- A control wire that is shorted to the chassis leaves its relay off, and the
  chip limits the current. With a switch on the low side, the same short would
  hold the relay on, also while the car sleeps.
- When an output switches off, the chip clamps the pin at about 46 V below the
  supply and takes the energy of the coil. The board has no flyback diode.
- The sense pin shows a shorted output. The current of a coil is too small to be
  measured well, so it only tells a connected coil from an open one.

The board has no low-side switches and no spare I/O.

## Inlet lock (LOCK A and LOCK B) {#inlet-lock}

The DRV8876 is an H-bridge with a 3.5 A peak rating, for a lock that draws 650 mA.
Three signals from the main MCU control it: two direction inputs and the sleep
input.

- The two direction inputs have pull-downs in the chip, so the motor is off while the
  MCU is in reset. The bolt stays where it is.
- The chip reads its mode pin when the sleep input goes high. The main MCU sets the
  sleep input, so the 3.3 V rail on the mode pin is stable by then.
- 3.3 kΩ from the current output to ground and the 3.3 V rail as the reference limit
  the motor current to 1 A.
- After an overcurrent the chip tries again by itself. Its fault output is not
  connected. LOCK FB shows whether the lock has moved, which also finds a broken
  wire and a jammed bolt.

# CAN {#can}

Each bus has one common-mode choke, one NUP2105L and a split 120 Ω
termination. The two transceivers of EV-CAN share one set of these. The VCM is an
end node of both buses; see [[EV-CAN#topology]] and [[Aphid-CAN#topology]].

From the header inwards, each bus has these parts:

1. The NUP2105L, which clamps both lines to ground.
2. The termination. Two 60.4 Ω resistors join CAN high and CAN low, and a
   4.7 nF capacitor goes from their midpoint to ground. The resistors are
   1206, for the power they take when a bus line is shorted to the battery.
3. The choke, a TDK ACT1210D of 100 µH.
4. The transceiver, or the two transceivers of EV-CAN.

The TJA1042 works without a choke at 500 kbit/s. EV-CAN runs to the inverter
and the charger, and the choke attenuates their common-mode noise before it
reaches the transceiver. A fitted choke can be bridged with two wires, and
a missing one needs a new board.

| Transceiver | Bus | MCU | Standby pin |
| --- | --- | --- | --- |
| 1 | EV-CAN | Main | Supervisor MCU |
| 2 | Aphid-CAN | Main | Tied low |
| 3 | EV-CAN | Supervisor | Tied low |

The STM32G431 has one CAN controller, so the supervisor has its own
transceiver on EV-CAN. The supervisor application keeps the controller in
restricted operation mode. It acknowledges frames, but the controller cannot
send a data frame or an error frame, so an error in the application cannot
become a torque request. The acknowledgement lets the main MCU send on EV-CAN
when the inverter and the charger are off, which an
[[main-firmware#service-mode|update of the supervisor]] needs.

The supervisor MCU drives the standby pin of the main MCU's EV-CAN transceiver.
A transceiver in standby cannot transmit, which is how the supervisor takes
the main MCU off the [[EV-CAN]] bus. A 10 kΩ pull-up holds the pin high
while the supervisor does not drive it, so the main MCU is also off the bus
while the supervisor is in reset. The supervisor's bootloader drives the pin low,
because the supervisor is updated through the main MCU. SAFE PWR is off then, so
the contactors cannot close.

The pull-up goes to the main MCU's 3.3 V rail, which supplies the logic
pins of that transceiver. On the supervisor's rail it would pull the pin low
when that rail fails, and the main MCU would stay on the bus.

The standby signal crosses from the supervisor's 3.3 V rail to the main
MCU's. A 1 kΩ series resistor limits the current that the supervisor's pin
pushes into a main rail that is down. The signal needs a 5 V tolerant pin
on the supervisor MCU. Such a pin has no diode to its supply, so a supervisor
without power should not pull the standby pin low. A supervisor without power
also leaves SAFE PWR off; see [[#outputs]].

The standby pins of the other two transceivers are tied low. The buck
converter is off while the VCM sleeps, so standby would save nothing.

# Between the two MCUs {#mcu-link}

- A serial link in each direction, through series resistors.
- An open-drain output of the supervisor MCU on the reset pin of the main MCU.
- The standby pin under [[#can]].

Each MCU has its own crystal and its own [[#debug|debug connector]].

The [[bootloader]] uses FDCAN1 on PB8 and PB9 on every board, so each MCU has
the bus that it is updated over on those pins:

| MCU | PB8 and PB9, FDCAN1 | PB12 and PB13, FDCAN2 |
| --- | --- | --- |
| Main | Aphid-CAN | EV-CAN |
| Supervisor | EV-CAN | No FDCAN2 |

PB8 is also the BOOT0 pin, and the receive line of an idle bus is high. The
option bytes of each MCU have to take the boot selection off the pin when
a board is first programmed, or the MCU starts in ST's bootloader.

# FRAM {#fram}

The main MCU stores its [[parameters#storage|parameters]] in an FM25V02A. The
supervisor MCU has no parameters and no FRAM.

| FRAM pin | Main MCU, SPI3 |
| --- | --- |
| CS | PD2 |
| SCK | PC10 |
| SO | PC11 |
| SI | PC12 |

The FRAM runs on the 3.3 V rail of the main MCU, with 100 nF at its supply pin.
A 10 kΩ pull-up on CS keeps it deselected while the MCU is in reset. WP and HOLD
are tied to 3.3 V.

# Timers and pin count {#timers}

| Timer use | Pins |
| --- | --- |
| PWM for LED GRN | One timer channel, so the LED fades while charging |

LED GRN is on TIM3 channel 4, PB1.

No other output needs PWM. The switches turn on and off in tens of
microseconds, so PWM stays at a few hundred hertz.

The main MCU uses all 52 I/O pins of the 64-pin package, and the supervisor MCU
about 26 of the 48-pin package.

The ten switch inputs, LOCK FB, CHG STOP, ACCEL HOME and the three accelerator inputs of the main MCU
need 5 V tolerant pins, because their clamps hold a pin above the 3.3 V rail. In
this package those are PC0, PC2 to PC4, PC6 to PC15, PA8 to PA15, PB3, PB5, PB7 to
PB9, PB15 and PD2. PB4 and PB6 tolerate only 5.5 V. PB6 is the sleep output of
the inlet lock, and PB4 drives the status LED.

# Debug connectors {#debug}

Each MCU has the footprint of a 14-pin STDC14 header on the underside of the board,
for the cable of an ST-LINK/V3. The header is a 2 x 7 surface-mount part with a
pitch of 1.27 mm. JLCPCB does not fit it. It is soldered by hand on a board for
development, and removed before the board goes into its enclosure.

SWDIO, SWCLK, SWO, NRST, 3.3 V and ground are connected. The two pins of the
virtual COM port are open.

After the [[bootloader]] is flashed once through this connector, firmware updates go
over Aphid-CAN.

# Placement {#placement}

The drawing is a suggestion for the layout, seen from the top. Solid boxes are parts
that already have a place in `ecus/vcm/hardware`, drawn at that place. Dashed boxes
are areas for the parts that do not. Each area is large enough for its parts. The
parts fill at most about three quarters of an area, counted by their courtyards.

![Placement of the VCM board with the header at the top, the load circuits under plug B, the inputs under plug A and the two MCUs at the bottom](/static/images/vcm_placement.svg#inline "Placement of the VCM board, top side")

- **Load current.** It stays in the upper right part of the board, between plug B,
  the reverse battery FET and the high-side switches. The loads return to the
  chassis, so their current does not flow in the ground of the board. The lock motor
  is the exception. Its bridge is close to the ground pins of plug B.
- **Turned MCUs.** Both MCUs are turned 180° from their place in KiCad. The output
  pins of the main MCU and the high-side control pins of the supervisor MCU then face
  the header.
- **Accelerator.** The accelerator pins of the two MCUs then face each other. The
  dividers, filters and clamps go between them, at the ADC pins. Each half stays on
  the side of its own MCU.
- **Supervisor supply.** The clamps of BRAKE 1, BRAKE 2 and INTLK for the supervisor MCU are
  in the same area. The 3.3 V rail of the supervisor is then one island in the power
  layer. Its EV-CAN transceiver is outside the island and gets the rail through a track.
- **Debug.** The two debug headers are on the underside, so they take no space on
  the top side. The drawing does not show them.
- **CAN.** The CAN pins of both MCUs face away from the transceivers. The signals go
  around the MCUs on an inner layer, next to a ground plane. At 500 kbit/s the extra
  length does not matter.

# References

- ST, VNQ7050AJ datasheet, DocID027405
- TI, LMR51606 and LMR51610 datasheet, SLUSEY1
- TI, TPS7B4255-Q1 datasheet, SBVS392
- TI, TPS7B4250-Q1 datasheet, SLVSCA0
- Vishay, SQD50P06-15L datasheet, document 69098
- TI, DRV8876 datasheet, SLVSDS7
- NXP, TJA1042 datasheet
- TDK, ACT1210D datasheet, cmf_automotive_signal_act1210d_en
