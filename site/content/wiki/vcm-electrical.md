---
title: VCM electrical design
category: Electronics
tags: [vcm, hardware, electronics, safety]
created: 2026-12-11
---

This page describes the circuit behind every pin of the [[vcm|DIY VCM]] and
the parts chosen for it. The pinout is under [[vcm#io]] and the design
targets are on the [[VCM requirements]] page.

The power sheet of the schematic in `ecus/vcm/hardware` follows this page.
The other sheets still have the earlier design.

# Parts {#parts}

| Function | Part | Count |
| --- | --- | --- |
| Main MCU | STM32G491VET6, LQFP100 | 1 |
| Monitor MCU | STM32G431CBT6, LQFP48 | 1 |
| CAN transceiver | NXP TJA1042T/3 | 3 |
| CAN bus protection | NUP2105L | 2 |
| Reverse-battery FET | Vishay SQD50P06-15L | 1 |
| Supply TVS diode | SMBJ20A | 1 |
| 5 V buck converter | TI LMR51610, 400 kHz PFM version | 1 |
| 3.3 V regulator | TI TLV75533 | 2 |
| Accelerator 5 V supply | TI TPS7B4255-Q1 | 1 |
| High-side switch | ST VNQ7050AJ, four channels of 50 mΩ | 2 |
| Low-side switch | ST VNL5090S5-E, one channel of 90 mΩ | 6 |
| Inlet lock H-bridge | TI DRV8876 | 1 |

The monitor MCU, the CAN transceiver, the bus protection and the 3.3 V
regulator are the parts of the [[can-usb]]. The main MCU is the
512 KB device of the [[bms]] controllers in a larger package, so the two
share one flash layout.

Every logic input of the switches and the H-bridge accepts 3.3 V levels, so
the MCUs drive them without level shifters.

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
- The 5 V rail also feeds the CAN transceivers and the supply pins of the
  low-side switches.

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
  The PP circuit is not on the schematic yet.
- With the key off and no cable, only the keep-alive output holds the
  converter on. A 1 µF capacitor on the enable pin holds it for about 90 ms
  after that output goes high-impedance. The bootloader has to drive the
  output within those 90 ms after a reset, or the VCM switches off during a
  firmware update.
- IGN comes from the Beetle's own wiring, on a different fuse than B+. With
  the B+ fuse blown and the key on, the enable pin sits above the
  converter's input. The converter allows 0.3 V above its input. The
  divider's 220 kΩ limits the current into the pin to about 50 µA.

The main MCU measures the protected supply through a divider of 1 MΩ and
100 kΩ. The divider is sized for the clamp voltage of the TVS diode, so the
ADC pin stays below 3.3 V without a clamp of its own.

## Sleep current

With the buck converter off, both MCUs, the CAN transceivers and the
low-side switches are unpowered. The parts that stay on B+ draw their
standby current:

| Part | Standby current |
| --- | --- |
| LMR51610 | 0.8 µA typical, 3 µA maximum |
| VNQ7050AJ, two | 0.5 µA maximum each |
| DRV8876 | 0.75 µA typical |
| TPS7B4255-Q1 | 3.25 µA maximum |
| B+ divider | 11 µA at 12 V |

That is about 20 µA, against a requirement of 0.1 mA. The PP wake circuit
draws current while a cable is plugged in, and has to fit in what is left.

# Inputs {#inputs}

Every pin has a small capacitor to ground at the header. A series resistor
sits between the pin and anything that reaches an MCU. Where both MCUs read
a signal, each has its own series resistor from the protected node, so an
unpowered or failed MCU cannot pull the signal away from the other.

| Signals | Circuit | Main MCU | Monitor MCU |
| --- | --- | --- | --- |
| IGN, CRANK, D1, D2, R1, R2, PARK BRK | Pull-down, divider, clamp, filter | Digital input | |
| BRAKE 1, BRAKE 2, INTLK | Pull-down, divider, clamp, filter | Digital input | Digital input |
| LOCK FB, CHG STOP | Pull-up, series resistor, filter | Digital input | |
| ACCEL 1, ACCEL 2 | Divider with pull-down, filter | Two ADC inputs | Two ADC inputs |
| ACCEL 5V | Divider | ADC input | ADC input |
| PP | Switched pull-up for measuring, wake circuit | ADC input, pull-up enable | |
| B+ | Divider | ADC input | |

The 12 V switch inputs have no input chip. A pull-down draws a few
milliamperes through the switch to keep its contacts clean. A divider
brings 18 V below 3.3 V and a clamp takes what a transient adds. The
filtered signal goes straight to a 5 V tolerant pin of the MCU, which has
its own Schmitt trigger.

LOCK FB and CHG STOP are switches to INLET GND, so they have pull-ups
instead.

Each MCU reads the two accelerator channels on two different ADCs. The
dividers scale the 5 V signals to the 3.3 V range. Their pull-downs make an
open wire read 0 V, which is below the sensor's 0.5 V minimum; see
[[accelerator]].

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

Both MCUs measure the voltage on the pin.

# Outputs {#outputs}

## High-side outputs

The two VNQ7050AJ switch 12 V from the protected supply to the load. Each
channel limits its current to at least 21 A, shuts down when it overheats
and reports its load current on the chip's one sense pin. An enable pin and
two select pins choose which channel the sense pin shows.

| Chip | Channel | Switched by | Sense and fault pins |
| --- | --- | --- | --- |
| 1 | STOP | Main MCU | Main MCU |
| 1 | REVERSE | Main MCU | Main MCU |
| 1 | LED RED | Main MCU | Main MCU |
| 1 | LED GRN | Main MCU, timer PWM | Main MCU |
| 2 | SAFE PWR | Monitor MCU | Monitor MCU |
| 2 | DCDC EN | Main MCU | Monitor MCU |
| 2 | two channels unused | | |

> [!IMPORTANT]
> SAFE PWR feeds the contactor coils, and only the monitor MCU switches it.
> Its input has a pull-down, so the output is off while the monitor is in
> reset or unpowered. The main MCU has one input on the same chip, for
> DCDC EN, and no access to the chip's sense or fault pins. A fault that
> shuts down the shared chip removes safe power. The contactors then open,
> which is the safe state.

Both MCUs measure the voltage on the SAFE PWR pin through a divider.

STOP and REVERSE are designed for LED lamps. ST rates one channel for a
single 27 W bulb, which is less than three 21 W stop lamp bulbs.

## Low-side outputs

Six VNL5090S5-E switch a load to ground: EV CTRL, FAN CTRL and IO 1 to
IO 4. Each limits its current to at least 13 A, shuts down when it
overheats and clamps its drain at about 46 V, so a relay coil needs no
flyback diode. Each has an open-drain status output to the main MCU.

The dual version of the switch, the VNLD5090-E, takes its supply from its
input pin and needs 4.5 V there. The VNL5090S5-E has a supply pin on the
5 V rail and switches on a 3.3 V input.

The four spare I/O also have a divider from the pin to the main MCU and a
place for a pull-up resistor. The divider reads the pin voltage, both as a
check on the output and as an input when the switch stays off.

## Inlet lock (LOCK A and LOCK B)

The DRV8876 is an H-bridge with a 3.5 A peak rating, for a lock that draws
650 mA. The main MCU has two direction inputs, a sleep input and a fault
output on it. A current output of 1 mA per ampere goes through a resistor
to an ADC input. The same resistor and a reference voltage set the current
limit. With nothing on the lock pins the bridge reports no fault, so the
car charges without a lock.

# CAN {#can}

Each transceiver has a common-mode choke, a NUP2105L and a split 120 Ω
termination on its bus. The VCM is an end node of both buses; see
[[EV-CAN#vehicle-buses]].

| Transceiver | Bus | MCU | Standby pin |
| --- | --- | --- | --- |
| 1 | CAN1 | Main | Monitor MCU |
| 2 | CAN2 | Main | Main MCU |
| 3 | CAN1 | Monitor | Tied low |

The STM32G431 has one CAN controller, so the monitor has its own
transceiver on CAN1. The monitor application keeps the controller in bus
monitoring mode and never transmits.

The monitor MCU drives the standby pin of the main MCU's CAN1 transceiver.
A transceiver in standby cannot transmit, which is how the monitor takes
the main MCU off the [[EV-CAN]] bus. The pin has a pull-up inside the
transceiver, so the main MCU is also off the bus while the monitor is in
reset.

# Between the two MCUs

- A serial link in each direction, through series resistors.
- An open-drain output of the monitor MCU on the reset pin of the main MCU.
- The standby pin under [[#can]].

Each MCU has its own crystal and its own debug connector.

# Timers and pin count {#timers}

| Timer use | Pins |
| --- | --- |
| PWM for the four spare I/O | Four channels of one timer, on the inputs of the low-side switches |
| Frequency and pulse measurement on the four spare I/O | Four capture channels of a second timer, on the read-backs |
| PWM for LED GRN | One timer channel, so the LED fades while charging |
| ADC trigger | One timer without pins, for the accelerator samples |

No other output needs PWM. The switches turn on and off in tens of
microseconds, so PWM stays at a few hundred hertz.

The main MCU uses about 60 of the 86 I/O pins of the 100-pin package. The
64-pin package has 52, which is why the VCM uses the larger one. The
monitor MCU uses about 25 pins and fits the 48-pin package.

# References

- ST, VNQ7050AJ datasheet, DocID027405
- ST, VNL5090N3-E and VNL5090S5-E datasheet, DS8791
- ST, VNLD5090-E datasheet, DS9044
- TI, LMR51606 and LMR51610 datasheet, SLUSEY1
- TI, TPS7B4255-Q1 datasheet, SBVS392
- TI, TPS7B4250-Q1 datasheet, SLVSCA0
- Vishay, SQD50P06-15L datasheet, document 69098
- TI, DRV8876-Q1 datasheet, SLVSDS6
- NXP, TJA1042 datasheet
