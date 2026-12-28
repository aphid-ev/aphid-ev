---
title: DIY BMS
category: Electronics
tags: [battery, electronics]
created: 2024-08-04
---

Each of the two [[batteries|battery sections]] has a DIY BMS. Analog
cell-monitoring front ends measure cell voltages and temperatures and
communicate with the local BMS controller over an isoSPI daisy chain.
Both BMS controllers switch the low side of their main contactor coils;
the front BMS also controls the precharge contactor. Each BMS reports pack
status over CAN2.

The BMS does not decide when the contactors close or open. It drives its
outputs as the VCM commands on CAN2 and opens them on its own only when the
command or safe power is lost, or to protect its cells.
[[contactors#roles]] describes how the BMS and VCM share contactor
control, [[safety#cell-protection]] the limits the BMS acts on, and
[[EV-CAN#vehicle-buses]] the CAN2 topology.

Both BMS controllers have an always-on 12 V supply from the primary
distribution box in the [[LV system#primary-distribution|LV system]]. A
controller sleeps with only the wake receiver of its CAN transceiver
alive. Traffic on CAN2 wakes it: the transceiver switches the board's
supply on, and the controller then keeps itself alive from the always-on
feed and decides when to sleep again, by the rule under
[[EV-CAN#sleep]]. The VCM can therefore reach a
BMS without the contactor coil supply being on, and so can the
[[can-usb|CAN/USB interface]] during service.

The [[display]] board uses the same transceiver and the same circuit. Both are
under [[#power]].

Safe power from the VCM is the supply of the contactor coils. It passes
through the board to the high side of every coil in the pack, and the board
switches the low side. A monitoring input tells the BMS whether safe power
is present.

The board also takes up the energy of the contactor coils, so that it does not
reach the VCM, see [[#outputs]].

# I/O

CAN2 passes both controllers on its way from the VCM to the
[[display|driver display]]. Neither of them is an end of the bus, so the
120 Ω termination on the board is not fitted.

The drawings show every port of each BMS controller in the wiring model and
what it connects to inside its pack, or where it leaves the pack.

![Schematic of the front BMS controller with every port and a label naming what it connects to](/static/generated/wiring/front_bms_i_o.svg#inline "Front BMS I/O")

![Schematic of the rear BMS controller with every port and a label naming what it connects to](/static/generated/wiring/rear_bms_i_o.svg#inline "Rear BMS I/O")

The front and the rear pack have the same board and the same connectors.

## Connectors {#connectors}

| Connector | Signals | Part |
| --- | --- | --- |
| Pack voltage | OUT+, OUT-, STACK+, STACK- | Phoenix Contact GMSTB, 4-way, 7.62 mm pitch, screw flanges |
| Shunt | SHUNT+, SHUNT- | Phoenix Contact GMSTB, 2-way, the same series |
| isoSPI | The pair to the first cell module | Molex Micro-Fit 3.0, 2-way |
| Positive contactor | COIL+, COIL-, auxiliary contact pair | Molex Micro-Fit 3.0, 4-way |
| Negative contactor | COIL+, COIL-, auxiliary contact pair | Molex Micro-Fit 3.0, 4-way |
| Precharge contactor | COIL+, COIL- | Molex Micro-Fit 3.0, 2-way |
| Main | B+, ground, safe power, CAN2, PACK ID | Molex Micro-Fit 3.0, 10-way |

GMSTB is rated 630 V (III/2). The drawings above show the pins. The main connector
has a short stub to the pack's MX-150 signal connector on the battery case.

| Phoenix Contact part | Plug | Angled header |
| --- | --- | --- |
| 4-way, GMSTB 2,5/ 4-STF-7,62 and 4-GF-7,62 | 1858785 | 1806245 |
| 2-way, GMSTB 2,5/ 2-STF-7,62 and 2-GF-7,62 | 1858769 | 1806229 |

| Molex Micro-Fit 3.0 part | Plug | Angled header |
| --- | --- | --- |
| Main, 10-way, dual row | 43025-1000 | 43045-1001 |
| Positive and negative contactor, 4-way, single row | 43645-0400 | 43650-0401 |
| Precharge contactor and isoSPI, 2-way, single row | 43645-0200 | 43650-0201 |
| Terminal, 18 AWG, gold | 43030-0039 | |

The headers and the terminals have 0.38 µm of gold. The numbers are from Molex's
series lists and distributor pages. JLCPCB had more than 500 of each 10-way and 2-way
header on 2026-12-23. The 4-way numbers follow the numbering of the 2-way parts. Check
them with Molex before ordering.

- A Micro-Fit 3.0 terminal takes wire up to 18 AWG with an insulation of at most
  1.85 mm (the same section), so the stub and the coil leads are 0.75 mm².
- Ground and safe power have two pins each on the main connector. The rear pack
  [[contactors#closing|closes both contactors at once]], and each coil starts
  at 2.4 A. With 0.75 mm² wire a pin carries 5 A in a 12-way connector with every
  pin loaded, for a 30 °C rise (Molex PS-43045, 2017-10-27, section 4.2). The
  peak is 4.8 A.
- B+ is not beside or facing safe power. A short there would feed the coils
  past the VCM monitor.
- COIL- is not beside the return pin of the auxiliary contact. That pin is ground, so
  a short between them closes the contactor as soon as safe power is on.
- The two 4-way plugs fit in each other's headers, so they need labels. If they
  are swapped in the front pack, the negative contactor stays open during
  precharge. `V_out` then stays at 0 V and the precharge fails.
- The isoSPI and precharge connectors are the same part, to have one part fewer to
  buy. Their plugs fit in each other's headers, so they need labels. If they are
  swapped, the cell boards do not answer. The firmware must not turn on the precharge
  switch before they have answered, because that would put safe power across the
  transformer of the first cell board.
- The isoSPI pair is isolated, but it runs between the modules, so damaged
  insulation there can put it at pack voltage. Its connector is on the
  high-voltage side of the board. Damaged insulation and swapped plugs together put
  pack voltage on the 12 V side.
- PACK ID tells the board which pack it is in. The wiring in the front pack
  ties it to ground, and the rear pack leaves it open. The input has to
  withstand 12 V.
- COIL- is beside the AUX pin. A short there holds a closed contactor closed after the
  BMS has opened its switch. Safe power still opens it, and the BMS sees the
  auxiliary contact and the switch status disagree with its output.

## Measurements

The BMS reports both voltages on CAN2. They agree once precharge is
complete, and the VCM takes that decision from them; see
[[contactors#closing]]. A voltage on the output terminals while only one
contactor of the pack is closed shows that the other one has welded.

Both packs measure the two voltages. The current shunt is in the front pack,
so only the front BMS uses its current input. The packs are in
series, so that one shunt measures the current of the whole string, and the
front BMS reports it on CAN2.

The precharge contactor is in the front pack, on the front BMS's third
output. Every board has the third output, and the rear BMS leaves it
unused.

# Design overview {#design}

The schematic starts from a blank sheet and is drawn from this page. The sections
below have the circuits and their values. The parts are listed under [[#parts]].

```mermaid
flowchart TB
    subgraph HV["Pack voltage"]
        HVC["Pack voltage plug<br/>OUT+, OUT-, STACK+, STACK-"]
        SHC["Shunt plug<br/>front pack only"]
        ISC["isoSPI plug<br/>to cell module 1"]
        DIVO["V_out divider"]
        DIVS["V_stack divider"]
        FILT["Shunt filter"]
        HVC --> DIVO
        HVC --> DIVS
        SHC --> FILT
    end
    subgraph BAR["Isolation barrier, 10 mm"]
        AMPO["AMC3330"]
        AMPS["AMC3330"]
        AMPI["AMC3302"]
        TRAFO["SM91501AL"]
    end
    subgraph LV["12 V side"]
        MCU["STM32G491RE"]
        ISO["L9963T"]
        FRAM["FRAM"]
        CAN["TJA1043"]
        PSU["5 V converter<br/>3.3 V regulator"]
        SW["3 low-side switches"]
        COIL["3 diodes and 6 clamps"]
        AUX["Pulse circuit for the<br/>auxiliary contacts"]
        CON["3 contactor plugs"]
        MAIN["Main plug"]
        MCU --- FRAM
        ISO --- MCU
        MCU --- CAN
        MCU --> SW
        MCU --> AUX
        SW --> COIL
        COIL --- CON
        AUX --- CON
        CAN -- INH --> PSU
        CAN --- MAIN
        MAIN -- B+ --> PSU
        MAIN -- Safe power --> COIL
    end
    DIVO --> AMPO
    DIVS --> AMPS
    FILT --> AMPI
    ISC --- TRAFO
    AMPO --> MCU
    AMPS --> MCU
    AMPI --> MCU
    TRAFO --- ISO
```

| Rail | Made by | Supplies |
| --- | --- | --- |
| Protected 12 V | B+ through the clamp and the diode | CAN transceiver, converter, pulse for the auxiliary contacts |
| 5 V | LMR51610, off in sleep | 3.3 V regulator, L9963T, CAN transceiver, supply pins of the switches |
| 3.3 V | TLV75533 | MCU, amplifiers, FRAM, logic pins of the L9963T and the transceiver |
| Safe power | The VCM | Contactor coils only |
| Isolated supplies | Inside each amplifier | The high-voltage side of that amplifier |

Every logic signal on the board has 3.3 V levels. The 5 V parts take them: the
L9963T and the transceiver have a pin for the logic supply, and the switches turn on
at 3.3 V.

# Current and voltage measurement {#measurement}

The BMS controller measures the current and both voltages itself, on the
high-voltage side of its board. Isolated amplifiers send the signals to the
ADC of the microcontroller on the 12 V side. The rear board is built without
the current channel.

| Channel | Part | Input |
| --- | --- | --- |
| String current | AMC3302-Q1 | ±50 mV from the shunt, which is ±500 A |
| `V_stack` | AMC3330-Q1 | ±1 V from a divider |
| `V_out` | AMC3330-Q1 | ±1 V from a divider |

Each amplifier has reinforced isolation and makes its own isolated supply.
`V_stack` and `V_out` have separate channels because STACK- and OUT- are at
different potentials while the negative contactor is open. `V_out` can be
about -200 V, and the amplifier measures negative voltages too.

A broken lead reads 0 V, because the divider then has no
voltage across it:

- On `V_stack`, the BMS finds it by comparing with the sum of the cell
  voltages.
- On `V_out`, the BMS can find it only while the pack is closed. It then
  stores the fault, see [[contactors#broken-v-out-lead]].

The figures for the amplifiers are from the TI datasheets SBASA35B (AMC3330-Q1)
and SBASA84A (AMC3302-Q1), and those for the ADC from ST DS13122 Rev 4.

## Voltage channels

Each voltage goes through five 1 MΩ resistors in series and a 20 kΩ resistor to the
high-side ground of the amplifier. All are 0.1 % and 25 ppm/°C. Two 100 kΩ resistors
of 1 % connect that ground to STACK- or OUT-, see [[#lead-protection]]. A 10 nF
capacitor across the 20 kΩ filters the input.

- The ratio is 261. The amplifier is linear to ±261 V and clips at about
  ±326 V. A pack is at most 204 V, with 48 cells at 4.25 V.
- Each 1 MΩ resistor has at most 39 V across it. The 1206 part in the list is
  rated 150 V.
- A reversed `V_out` of -200 V puts -0.8 V on the amplifier, inside its linear
  range. It reads as negative, and the BMS reports it as 0 V.
- The divider draws 39 µA. On `V_stack` this never stops, and takes 0.34 Ah a
  year from the cells.
- The high-side ground floats behind 200 kΩ. Its supply is isolated, so only the
  current of the divider flows there. When the pack moves against the chassis, the
  4.5 pF across the amplifier also drives a current through the 200 kΩ. For 50 V at
  10 kHz this is about 0.2 V after the filter, by calculation. It has to be checked
  with the inverter running.

| Error of one channel at 204 V | Worst case |
| --- | --- |
| Amplifier gain, 0.2 % and 45 ppm/°C over 60 °C | 1.0 V |
| Divider, with 0.1 V from the 100 kΩ resistors | 1.1 V |
| Amplifier offset, bias current and linearity | 0.2 V |
| ADC, 5.6 LSB of 12 bits | 1.0 V |
| **Sum** | **3.3 V** |

The [[contactors#closing|closing sequence]] needs `V_out` within 5 V of
`V_stack`. Two channels at opposite limits differ by 6.6 V, so each channel is
calibrated at 0 V and at one known voltage when the board is brought up. The
drift that is left is about 1.5 V for a channel and 3 V between two. The 10 V
limit of the precharge holds without calibration. The error of the ADC reference
is the same in both channels and cancels in the comparison.

The high-voltage side of each amplifier has 1 µF on DCDC_OUT, 100 nF on HLDO_IN and
100 nF on HLDO_OUT. On the 12 V side LDO_OUT connects to DCDC_IN with 100 nF, and VDD
has 1 µF. The current amplifier has the same capacitors. The application figures in the
two datasheets also have 1 nF on DCDC_OUT, HLDO_OUT and VDD. The board leaves them out,
because 100 nF in a small package has about the same inductance.

## Current channel

The shunt gives 35 mV at the 350 A trip limit. The amplifier is linear to
±500 A and clips at about ±640 A. Its two inputs have 10 Ω each and 10 nF
between them, as in the TI datasheet. A ferrite bead in each input and in the ground
lead reduces the emissions of the amplifier's own converter (figure 9-1). The delay is far below the 100 ms of the
trip.

- The offset is up to 50 µV, or 0.5 A. That would be 12 Ah in a day, 9 % of the
  pack.
- The string current is zero while the contactors are open. The BMS measures the
  offset then and subtracts it. A drift of 0.5 µV/°C leaves 0.1 A after a 20 °C
  change, or 2.4 Ah in a day of driving.
- The offset is the mean over 200 ms, and the measurement starts when the outputs have
  been open for 100 ms. It repeats until a contactor closes. The BMS does not take an
  offset above 1 A. A broken shunt lead or a current through a welded contactor would
  otherwise be subtracted from every later reading. The three figures are proposals.
- A broken shunt lead drives the reading to a limit. The bias current of the
  amplifier, 28 to 49 µA, lifts an open input past 64 mV. This is calculated
  from the input resistance and has to be checked on the bench.
- The BMS treats a current reading at the limit as above 350 A. It cannot tell a
  broken lead from a short circuit, so both trip after 100 ms, see
  [[safety#cell-protection]].
- The shunt pair has no fuses. Its two leads are at the same potential within
  millivolts, and every other pack potential on the board is behind resistors, apart
  from the pins of the connector.

## From the amplifiers to the ADC

The amplifiers and the MCU run on the same 3.3 V rail. The amplifiers draw up to
122 mA together, the same at 3.3 V as at 5 V, so 3.3 V gives less heat.

Each amplifier has two outputs around 1.44 V. Both go through 1 kΩ to an ADC
pin, with 10 nF and 1 MΩ from the pin to ground. The ADC measures the
difference between them. The internal reference of the STM32G491 is set to
2.9 V. Its midpoint of 1.45 V fits the 1.39 to 1.49 V of the amplifiers, and the
ADC allows 0.18 V from the midpoint. No operational amplifier is needed. The
2.9 V setting needs at least 3.135 V on the 3.3 V rail.

A channel is unknown when one of these holds:

| Check | Fault it finds |
| --- | --- |
| The common DIAG line is low | The isolated supply of an amplifier is dead. The three open-drain outputs share one MCU input with a 47 kΩ pull-up. |
| The mean of the two outputs is outside 1.3 to 1.6 V | The amplifier has no 3.3 V supply, or a connection to the ADC is broken. DIAG cannot show a lost 3.3 V supply. |
| A voltage reads more than ±280 V | The input is open at the 20 kΩ resistor. |

For the mean, the ADC also measures each of the two pins against ground.

An intact `V_out` with nothing connected passes these checks and reads 0 V. A
broken lead passes them too, and is found as described above.

## Protection of the voltage leads {#lead-protection}

STACK+, STACK-, OUT+ and OUT- have no fuses. The resistors of the divider limit the
current instead. The first one sits right at each pin of the connector:

- **Positive leads.** The five 1 MΩ resistors of the divider.
- **Negative leads.** Two 100 kΩ resistors in series, 2512, rated 1 W and 500 V each.
  With 408 V across the pair, 2 mA flows and each takes 0.4 W, so they survive a
  lasting short.

Only the pins and the first pad after each of them can carry a large current. They
keep the distances under [[#insulation]] to each other and to everything else.

A fuse on the board would not protect the leads in front of it. The main fuse does not
protect them either, because it is on the other side of the negative contactor. A thin
lead melts in a short, but the arc can continue at 200 V DC. The leads are therefore
made so that a short needs two faults:

- The board sits beside the shunt and both contactors, and the leads are short.
- Each lead has a sleeve over its own insulation, and the positive and negative leads
  are routed apart.
- Each lead is too short to reach another potential or the case if it comes loose.
- A lead that cannot be made this way gets a fuse for the pack's DC voltage at its
  busbar end.

## Insulation {#insulation}

The basis is IEC 60664-1 with pollution degree 2 and material group III. The
pack is 408 V when every cell is at its 4.25 V trip limit, and the distances
are for 500 V.

| Between | Insulation | Creepage |
| --- | --- | --- |
| Circuits at different pack potentials, such as STACK+ and OUT+ | Basic | at least 5 mm |
| Pack voltage and the 12 V side | Reinforced | at least 10 mm |
| Pack voltage and the aluminium case | Reinforced | at least 10 mm |

The distances follow from the extract of the standard's table in TI SLUP419,
table 3. The conformal
coating does not reduce them.

The same distances apply to the isoSPI pair and its connector. The amplifiers
have at least 8 mm creepage across the package. That is enough for the package,
because its material is in group I, which needs half the distance of group III.
The board under it is group III and needs the 10 mm, so it has a slot there.

## Placement

![Placement sketch of the BMS board with the high-voltage side, the isolation barrier and the 12 V side](/static/images/bms_placement.svg#inline "Placement of the BMS board, top side")

The outline of about 110 mm by 125 mm and the sizes of the parts are
estimates. The batteries are not designed yet, so they can be made to fit the
board.

- The barrier is a straight line across the board. Only the amplifiers and the
  isoSPI transformer cross it.
- Each voltage circuit runs in one direction from the connector through the
  divider to the amplifier. The resistors of a divider are in a line, so that parts
  beside each other are close in voltage.
- The programming header is at the edge farthest from the pack voltage. Firmware work
  on the bench is done with the pack voltage and shunt plugs out.

# Contactor outputs {#outputs}

Three ST VNL5090S5-E switch the low side of the coils. It is the low-side switch
of the VCM, and it has the same circuit here, see
[[vcm-electrical#low-side-outputs]]. The figures are from its datasheet unless
another source is named.

| Coil | Current | Source |
| --- | --- | --- |
| DCNHE250MFA-B, main | 2.4 A at the start from 12 V, then about 2.5 W, or 0.2 A | Littelfuse datasheet, Rev 052226 |
| DCNHE30PF12-F, precharge | At most 0.5 A at 12 V, or 0.67 A at 16 V. The coil takes 5 to 6 W. | Littelfuse datasheet, Rev 121125 |
| Any contactor with a plain coil | At most 1.3 A | The limit under coil energy below |

- The switch limits at 13 A or more. At 2.4 A and 180 mΩ, its resistance at
  150 °C, it dissipates 1 W. The package has 47 °C/W on a four-layer board, so it
  can carry the start current without a time limit.
- The DRV8803 of the old schematic allows 2 A on one channel and 1 A on each of
  four. That is below the start current.

A 100 kΩ resistor pulls each input low. The outputs are off while the MCU is in
reset, has no supply or runs the bootloader, which leaves these pins alone.

## Feedback

The status output of each switch goes to its own MCU input. While safe power is
present it shows these faults:

| Switch | Status | Meaning |
| --- | --- | --- |
| Off | High | Normal |
| Off | Low | The coil is open, the output is shorted to ground, or the switch does not open |
| On | High | Normal, or the coil is open |
| On | Low | The switch has overheated, as with a shorted coil |

- The status is valid 1.1 ms after the switch turns off. Without safe power it is
  always low while the switch is off.
- The status cannot tell an open coil from a switch that does not open. The checks
  under [[contactors#closing]] stop the close in both cases.
- The off state needs a small current through the coil to lift the output above
  1.7 V. The electronics in the main contactor may pass too little, which has to
  be checked on the bench.

## Coil energy {#coil-energy}

The outputs work with a coil economiser and with a plain coil. A main contactor
with an economiser puts no voltage of its own on its terminals when the current
stops. That was measured on the bench with the older DCNEV250-M, see
[[vcm-electrical#safe-pwr|SAFE PWR]], and the DCNHE250 is expected to do the same.
A plain coil drives its terminals far past the supply. Each of the three outputs
therefore has these parts:

- A 100 V, 3 A Schottky diode from safe power to COIL+. When the VCM cuts safe
  power, a plain coil pulls COIL+ negative. The diode keeps that voltage away from
  the VCM and from the other contactors.
- An SMBJ30CA from COIL+ to ground. It takes the energy when the VCM cuts safe
  power.
- An SMBJ30CA from COIL- to ground. It takes the energy when the BMS opens the
  switch.

The SMBJ30CA breaks down between 33.3 and 36.8 V (Vishay document 88392, revision
2024-01-09). That is above the 32.4 V clamp of the VCM's supply and below the 41 V
at which the switch clamps.

**Limit for a plain coil.** A main contactor with a plain coil may draw at most
1.3 A at 16 V, which is about 12 W at 12 V.

- The limit comes from the VCM. One channel feeds the coils of both packs all the
  time. At 100 mΩ it reaches the 3.6 W of [[vcm-electrical#lamps-and-heat]] at 6 A.
  Four coils of 1.3 A and the precharge coil together stay below that.
- At 1.3 A a clamp takes about 50 W at first. The SMBJ30CA is rated for 200 W in a
  pulse of 10 ms at 25 °C, and for half of that at 85 °C (figures 1 and 2). The
  current of the coil has to fall to half within 10 ms.

The diode takes at most 0.79 V from the coil at 3 A (the B3100 under [[#parts]]). The
DCNHE250 needs up to 9 V to pick up, so safe power has to be at least 9.8 V.

| What opens the coil | Decay of the current in a plain coil |
| --- | --- |
| VCM cuts safe power | 0.4 times the coil's time constant |
| BMS opens the switch | 0.7 times |
| For comparison, a plain diode across the coil | 3 times |

These are calculated for 16 V. The DCNHE250 releases in at most 10 ms and picks up
in at most 25 ms (Littelfuse datasheet, Rev 052226). The
[[contactors#closing|closing sequence]] waits 50 ms after it opens the precharge
contactor. The DCNHE30 has the same times, but may release
only at 0.6 V, or 25 mA. The release times have to be measured on this circuit.

If the clamp at COIL- fails short, that contactor closes with safe power. The weld
checks find that. If the clamp at COIL+ fails short, the VCM's switch limits the
current and every contactor in both packs opens.

## Safe power input

Safe power goes through 100 kΩ over 10 kΩ with 100 nF to an ADC input, as on the
VCM. 12 V reads as 1.09 V. The delay is 0.9 ms, against the 100 ms that the
[[contactors]] page allows. The input is ahead of the diodes to the coils, so a coil cannot disturb it. The
threshold is set in the firmware.

# isoSPI {#isospi}

One ST L9963T connects the MCU to a single chain of six cell boards. The cell
boards have the ST L9963E. The figures are from ST DS13590 Rev 4 (L9963T) and
DS13636 Rev 12 (L9963E).

| L9963T pin | Connection |
| --- | --- |
| VDD | 5 V, at most 14 mA while it communicates |
| VIO | 3.3 V |
| NSLAVE | Ground, so the MCU is the SPI master |
| ISOFREQ | 10 kΩ to ground, for 333 kbit/s. An unpopulated 0 Ω resistor to 3.3 V allows 2.66 Mbit/s. |
| TXAMP | 10 kΩ to ground, for the low amplitude that the L9963E starts with |
| SPI, BNE, TXEN | MCU |
| DIS | MCU, with 10 kΩ to 3.3 V |

BNE tells the MCU that an answer has arrived. TXEN is low while the MCU reads
the answers to a burst command, so that nothing is sent on the chain.

The line has the parts of ST's figure 16 and table 27, between the L9963T and the
transformer:

- Two 60 Ω resistors in series from ISOP to ISOM, with 6.8 nF from their midpoint to
  ground.
- 22 pF from ISOP and from ISOM to ground.
- A USBLC6-2SC6 across the pair, with its supply pin on the 5 V of the L9963T and 1 µF
  from there to ground. ST's figure has VCOM there. That is the 5 V output of the
  L9963E, and the L9963T has no such pin. Its line driver is supplied from VDD.

VDD has another 1 µF and 100 nF at the pin, and VIO has 100 nF. ST gives no values for
these.

## Second channel {#second-channel}

The board has footprints for a second L9963T, its line parts and a second isoSPI
connector. They are not populated. With them the chain can later become a ring, which
reaches every cell board after a single wire has broken. The populated board uses one
chain.

The second channel uses the other half of the transformer. It shares SCK, MISO and
MOSI on SPI1 with the first and has its own NCS, BNE, TXEN and DIS.

## Transformer

The transformer is a Bourns SM91501AL. It is made for 1600 V DC working voltage,
is tested at 4300 V DC, and has two channels with common-mode chokes. The other
channel is for the [[#second-channel|second channel]]. Bourns gives at least 10 mm of creepage in its
application note on BMS transformers, which is the distance under [[#insulation]].

ST names the Sumida ESMIT-4180/A. It is tested at 3.75 kV but is only 7.1 mm by
5.2 mm, so it cannot have 10 mm of creepage.

Bourns calls the insulation of the SM91501AL functional, not reinforced. The cell
board at the other end of the pair therefore needs a transformer of its own. ST's
AEK-POW-BMSCC board has one on each port. The
pack voltage then reaches the 12 V side only when both have failed.

ST does not list the SM91501AL for the L9963T. The signal has to be checked on the
bench with six boards on the chain.

## Reading the cells

A frame of 40 bits takes 120 µs at 333 kbit/s. ST gives 3 ms for the answer to a
burst command. The L9963T stores 20 frames, and the longest burst is 18.

| Step | Time |
| --- | --- |
| Conversion of all cells with the 9.28 ms filter | up to 21 ms |
| Three bursts from one board: cells, diagnostics, NTCs | 9.3 ms |
| Three bursts from all six boards | 56 ms |
| **Whole cycle** | **77 ms** |

The BMS reads the pack every 100 ms. The status every 10 ms carries the latest
values. The trip on the string current does not depend on the chain. The fast rate
would be about seven times faster on the bus, but nothing needs it, and the slow
pulses tolerate more noise.

Every frame has a CRC and the address of the board. A broken wire silences every
board behind the break, and a dead board stops answering. The BMS counts the time
since the last valid values of each board. At 500 ms, five missed cycles, it sets
the open request under [[safety#cell-protection]].

## Wake and sleep

- The MCU pulls DIS low, and the L9963T is ready after 1.06 ms.
- A frame on the line wakes the first cell board. Each board needs up to 2 ms and
  then wakes the next, so six boards take about 12 ms. One frame has 40 pulses,
  and 37 always wake a board. The MCU then gives the boards their addresses.
- To sleep, the MCU sends the sleep command to all boards before it switches its
  own supply off.
- If the BMS stops without sending it, the boards go to sleep by themselves when
  they have had no command for 2 s. This is their longest communication timeout.

# Power supply and sleep {#power}

From the B+ pins inwards, the supply has these parts:

1. An SMBJ30CA from B+ to ground. It clamps transients of both polarities at
   48.4 V or less and stands off a reversed battery. The lowest limit behind it is
   the 58 V of the CAN transceiver.
2. A B3100 Schottky diode in series, against a reversed battery.
3. The CAN transceiver, which is always supplied.
4. A TI LMR51610 that makes 5 V, 400 kHz PFM version. The transceiver switches it.
5. A TI TLV75533 that makes 3.3 V from the 5 V.

The clamp and the diode are the same parts as at the coils, so that JLCPCB loads
fewer different parts. The supply alone would need only 1 A in the diode. The coils
cannot use a clamp for 20 V, see [[#coil-energy]].

The converter and the 3.3 V regulator are those of the VCM. The coil current does
not pass through this supply.

| Part of the circuit | Values |
| --- | --- |
| Converter input | 2.2 µF and 100 nF, 100 V |
| Converter output | 33 µH and 22 µF, 25 V |
| Feedback | 120 kΩ over 22 kΩ, 1 %, for 5.16 V |
| Bootstrap | 100 nF, 16 V |
| Regulator | 1 µF at the input and at the output |

The feedback resistors are those of the VCM. The other values are from TI SLUSEY1B,
table 8-1 and section 8.2.2, and from the TLV755P datasheet.

| Load | 3.3 V | 5 V |
| --- | --- | --- |
| Isolated amplifiers | 122 mA | |
| MCU, with an allowance for its peripherals | 60 mA | |
| L9963T | 12 mA | 14 mA |
| CAN transceiver, while it sends | | 65 mA |
| FRAM, pull-ups and the switches | 5 mA | 1 mA |
| 3.3 V regulator | | 199 mA |
| **Sum** | **199 mA** | **279 mA** |

The converter is rated for 1 A and the regulator for 500 mA. The regulator
dissipates 0.37 W. It holds 1 % up to 85 °C, which is 3.27 V. The ADC reference
needs 3.135 V, see [[#measurement]].

## CAN transceiver {#transceiver}

The transceiver is an NXP TJA1043T in SO-14. It is the TJA1042 of the other boards
with a sleep mode and an output that switches the supply. The figures are from its
datasheet, revision 7.0.

| Property | Value |
| --- | --- |
| Sleep current, typical and maximum | 18 and 30 µA |
| Pattern that wakes it | Dominant, recessive, dominant, each at least 3 µs, within 0.5 ms |
| TXD dominant time-out | 0.4 to 1.5 ms |
| Goes to sleep by itself when its 5 V or 3.3 V is missing | after 100 to 350 ms |
| Battery voltage, absolute maximum | 58 V |

One bit at 500 kbit/s is 2 µs, so each part of the pattern needs two equal bits in a
row. Whether a frame has the pattern depends on its content. This was calculated for
the frames on CAN2 with their stuff bits:

- The contactor command with every contactor open always has it, for all 16 values of
  the alive counter. The VCM sends this command first.
- Of all 4,096 combinations of the first byte and the counter, 10 do not have it. The
  next command, 10 ms later, then has it.
- About 0.4 % of the parameter requests do not have it, and a repeated request has the
  same bits. The request for the firmware version has it for every node. The service
  tool therefore sends that request first, and repeats it until the node answers.

Each of the three supply pins has 100 nF. WAKE is not used and goes to ground, and
SPLIT stays open. The bus has the protection and the choke of the
[[vcm-electrical#can|VCM]], but no termination.

INH drives the enable pin of the converter, with 100 kΩ to ground. Two MCU pins
drive EN and STB_N:

| State | STB_N | EN | INH |
| --- | --- | --- | --- |
| Normal | High | High | On |
| Standby, after a wake or while the MCU is in reset | Low | Low | On |
| Go to sleep, held for more than 50 µs | Low | High | Turns off |

- The transceiver pulls both pins low, so a reset of the MCU does not switch the
  supply off.
- **Bootloader.** It has to set both pins high to use the bus. Pull-up resistors
  cannot do this job. When the board goes to sleep and the MCU loses its supply,
  a pull-up would lift STB_N, and that edge wakes the transceiver again. The
  bootloader does not drive the pins yet.
- The transceiver has no time-out for an MCU that does not put it to sleep. A board
  that stays in the bootloader, or whose MCU does not start, stays on.
- A bus frame just before the go-to-sleep command keeps the transceiver awake. The
  MCU then still runs, and has to handle the wake or try again.

## Sleep current

| Part | Typical | Maximum |
| --- | --- | --- |
| TJA1043 | 18 µA | 30 µA |
| LMR51610, off | 0.8 µA | 3 µA |
| SMBJ30CA | | 1 µA |
| **Sum** | **19 µA** | **34 µA** |

That is at most 0.3 Ah a year for each BMS from the 12 V battery. Everything else
on the board has no supply while it sleeps.

## Start

| Step | Time |
| --- | --- |
| Wake frame to INH | 0.1 ms |
| 5 V soft start | 2.3 ms typical |
| MCU out of reset | 0.4 ms |

The MCU runs about 3 ms after the first frame, plus the start of the 3.3 V
regulator. The VCM needs a valid status within 500 ms. The bootloader waits 500 ms
today, so the limit is only met when it
[[bootloader#power-on|starts the application at once]].

## Low supply voltage

The brown-out reset of the MCU is set to its highest level in the option bytes. It
resets at 2.76 to 2.86 V on the 3.3 V rail. The pins then go high-impedance, the
pull-downs switch every contactor output off, and the transceiver keeps the
converter on. After the reset the BMS follows [[contactors#bms-rules]] and closes
nothing without a command.

If the 5 V stays below 3 to 4.3 V for 100 to 350 ms, the transceiver goes to sleep and
switches the converter off. The contactors are then open. The next traffic on CAN2
starts the board again.

Between the reset level and 3.135 V the MCU runs, but its ADC reference is not
valid. The firmware measures its own supply and reports the voltages and the
current as unknown in that range.

# State of charge {#soc}

Each BMS estimates the state of charge of its own 48 cells with a Kalman filter. The
packs are in series, so the same charge flows through both, but their cells differ.
The [[vcm]] shows the lower of the two packs. No firmware implements this section or
[[#current-limits]] yet.

The figures marked as proposals below are starting values. They have to be checked
against measurements on a Zoe cell module.

## Charge counter {#charge-counter}

The front BMS is the only one with a shunt, so it counts the charge for both packs.

- It takes a current value every millisecond. Each value is the mean of many ADC
  samples spread over that millisecond. One step of the ADC is about 0.35 A, and
  the mean has a finer resolution. It also reduces the ripple from the inverter.
- It subtracts the offset that it measured with the contactors open, see
  [[#measurement]].
- It adds the result to a counter in whole numbers. The counter stands still while
  the contactors are open.
- A millisecond without a valid measurement adds nothing. The BMS makes an open request
  when the measurement has been lost for 500 ms, so at 250 A this is at most 0.03 % of
  the pack.

The front BMS sends the counter on CAN2 as a signed 32-bit number in mA·s, positive
out of the battery. It starts from zero when the board starts, and it wraps. Only the
difference between two readings has a meaning, and that is correct up to 596 Ah in
either direction. A pack holds about 130 Ah.

A lost message loses no charge, because the next one has the sum. If the front BMS
restarts, the counter jumps. A receiver rejects a difference larger than 640 A could
have caused in the time between the readings. It then starts from the new reading and
increases the uncertainty of its estimate. A smaller jump can pass, and is worth at
most 0.14 % of the pack over one second.

Only the state of charge uses the counter. The limits and trips under
[[safety#cell-protection]] use the string current that the front BMS sends every 10 ms.

## The filter {#soc-filter}

Each cell has its own filter with two numbers, the state of charge `x` and the
variance `P`, which says how uncertain `x` is. Both BMS controllers run the same code
once a second. The front BMS reads its own counter, and the rear BMS the one from
CAN2.

The filter has a simple model of the cell. The terminal voltage is the open-circuit
voltage (OCV) minus the drop over two resistances:

```text
V = OCV(x) - I * R0 - V_slow
```

`OCV(x)` is a table in the firmware. `R0` is the part of the resistance that acts at
once. `V_slow` is the part that builds up and fades over about a minute. It is the
current times `R1` through a low-pass filter, and one value serves all cells. The
filter calculates `V_slow` and does not estimate it.

Every second has two steps.

**Predict.** The charge that left the cell lowers the state of charge. The uncertainty
grows, because the current and the capacity are not exact:

```text
x = x - gain * charge / capacity
P = P + Q
```

**Correct.** The filter calculates which voltage the model expects at `x` and compares
it with the measured voltage. `V` and `I` are means over the same second:

```text
error = V - (OCV(x) - I * R0 - V_slow)
K     = P * H / (H * H * P + N)
x     = x + K * error
P     = (1 - K * H) * P
```

- `H` is the slope of the OCV table at `x`, in volts for the whole range. Where the
  curve is flat, a voltage says little about the state of charge. `H` is then small,
  and so is the correction.
- `N` is the variance of the voltage error. It grows with the square of the current,
  because an error in `R0` matters more at a high current.
- `K` is how much of the voltage error goes into `x`. It is large when the estimate is
  uncertain and small when the voltage is.

The current therefore gives the fast changes, and the voltage slowly removes the
drift. `x` is one number and not a vector, so the filter needs no matrices.

## Tuning {#soc-tuning}

Most of the voltage error comes from the OCV table and the resistance. It is about the
same from one second to the next, so many readings do not average it out. The filter
assumes that every reading has a new error. `N` therefore has to be much larger than
the noise of the voltage measurement, or the filter trusts the voltage too much. The
proposal is the square of 250 mV for each reading at zero current. A model error of 10 mV that lasts
for ten minutes, or 600 readings, has the same weight.

A simulation of three hours of driving on 2026-12-28 gave the errors below. It used an
approximate OCV curve for an NMC cell and a cell that follows the same model as the
filter. A real cell gives larger errors.

| Fault put into the simulation | Error after 3 h |
| --- | --- |
| Current gain 5 % wrong, the tolerance of the shunt | 2.2 % |
| Capacity 5 % wrong | 2.2 % |
| Current offset of 0.5 A | 0.7 % |
| Resistance 50 % too high | 1.0 % |
| OCV table 10 mV wrong | 1.0 % |
| Estimate 15 % wrong at the start, before the correction at start | 0.3 % |

Voltage errors between 100 and 500 mV in `N` changed the result by less than 0.3 %, so the
tuning is not critical.

The gain and the capacity only matter as a ratio. Two voltages of a rested pack with a
known charge between them give that ratio, which removes the tolerance of the shunt.

## Start and sleep {#soc-start}

The BMS stores `x` and `P` of every cell in its [[parameters#storage|FRAM]] while it
runs. The board has no clock in sleep, so it does not know how long the cells have
rested.

At start it loads the stored values and makes one correction with the cell voltages
before the contactors close. It uses the square of 15 mV for `N`, because cells that have not rested
for long are a little off their OCV. It takes `P` as at least 3 % squared, because `P`
does not include the errors of the model.

If the FRAM holds no valid copy, `x` comes from the OCV table alone. The BMS reports
the state of charge as unknown until it has read every cell.

## What the BMS reports

The state of charge on CAN2 is that of the lowest cell, on a scale between two resting
voltages that are parameters. 100 % is **4.10 V**, which is also the default where
[[#charge-stop|charging stops]]. 0 % is **3.40 V**, a proposal.

The filter uses the `f32` type, unlike the rest of the control code. It calculates
once a second and not every 10 ms, partly because an `f32` cannot hold the small steps.
With 130 Ah and 10 ms, a current of 1 A disappears in the rounding. Protection and
current limits use whole numbers.

## Parameters {#soc-parameters}

| Parameter | Start value |
| --- | --- |
| Capacity | 130 Ah, from two 65 Ah cells in parallel |
| Gain of the current | 1.00 |
| `R0`, `R1` and the time constant of `V_slow` | From the measurement of a module |
| Voltage error at zero current, and its increase with current | 250 mV, and 4 mV for each ampere |
| Current error in `Q` | 0.5 A that lasts for a minute |
| Voltages for 0 % and 100 % | 3.40 V and 4.10 V |

The OCV table is a constant in the firmware.

# Current limits {#current-limits}

Each BMS reports the largest discharge current and charge current that its cells can
take. The VCM keeps the torque and the charger within the lower limit of the two packs.
The charge limit applies to regeneration and to the charger.

The limits do not use the state of charge. An error in the estimate can then not
overload a cell.

Each limit is the lowest of three values.

1. **Fixed maximum.** 250 A for discharge, from the main fuse, and 100 A for charge.
   The second is a proposal.
2. **Temperature.** The maximum falls in a straight line to zero before the cell
   reaches the temperature of an open request. The lowest and the highest sensor both
   count.
3. **Voltage.** The current that would bring the lowest cell down to 3.20 V, or the
   highest cell up to 4.10 V.

| Temperature, proposal | Discharge | Charge |
| --- | --- | --- |
| Zero at or below | -18 °C | 2 °C |
| Full between | 0 °C and 45 °C | 12 °C and 38 °C |
| Zero at or above | 53 °C | 43 °C |

## Voltage limit {#voltage-limit}

```text
discharge = I + (V_lowest - 3.20 V) / R
charge    = (4.10 V - V_highest) / R - I
```

`I` is the string current, positive for discharge. A result below zero counts as zero.

An example is a lowest cell at 3.30 V while 100 A flows, with `R` at 1 mΩ. The cell has
100 mV left, which is another 100 A, so the limit is 200 A. If the driver uses it and
the cell reaches 3.20 V, the last term is zero and the limit stays at the current that
flows. If the cell goes below 3.20 V, the limit falls below the current.

Each new reading corrects the result, so `R` does not have to be exact. A value that is
too high gives a limit that starts low and rises as the current does. A value that is
too low lets the voltage pass the limit before the next readings correct it. The limit
swings if `R` is less than half of the real resistance. `R` is therefore set
above the resistance measured after 10 s. The proposal is 1 mΩ for two cells in
parallel until a module has been measured.

`I` has to be the current from the same moment as the voltages, not the latest one. The
BMS reads the cells every 100 ms, and one reading takes 77 ms, see [[#isospi]].
A simulation combined the old voltage with the latest current. With `R` at two thirds of
the real value and no limit on the rate of change, the limit swung between 3 A and
218 A, where the correct limit was 93 A. The current from the same moment gave 93 A
without swings. The BMS therefore calculates the voltage limit once
for each new reading of the cells.

## Changes of the limits

The reported limit moves towards the calculated one every 10 ms. It falls by at most
500 A/s and rises by at most 50 A/s. The fast fall protects the cell. The slow rise
keeps the torque from pumping when a cell is close to its limit. Both rates are
proposals.

The voltages 3.20 V and 4.10 V are inside the 3.00 V and 4.15 V of the
[[safety#cell-protection|open requests]], so the limits act first. Both limits are zero
until the BMS has read every cell once.

At 4.10 V the charge limit is zero, so a full car has no regeneration at first.

## Parameters

The fixed maxima, the temperatures, 3.20 V, 4.10 V and `R` are BMS parameters. The BMS
refuses a voltage outside the open request limits. All of them can only be written in
the [[parameters#safe-state|safe state]].

# Balancing {#balancing}

The BMS balances only when the VCM asks for it. If each BMS balanced to the lowest cell
of its own pack, the two packs could drift apart.

- While the charge cable is connected, the VCM takes the lowest cell of both packs from
  the cell extremes on CAN2. It sends that voltage to both BMS controllers in the
  contactor command. Zero means no balancing.
- Each BMS discharges the cells that are more than 5 mV above that voltage, a proposal.
- The BMS stops when the command is lost, when the target is zero, or when it has
  tripped.
- The BMS ignores a target below the balancing floor of 3.60 V, a proposal. A cell that
  loses charge by itself, or a wrong target, can then not empty the others. Balancing
  waits until the charger has brought the lowest cell up to the floor.

The floor is a BMS parameter. The BMS refuses a value below the 3.20 V of the
[[#voltage-limit|voltage limit]]. Like the other limits, it can only be written in the
[[parameters#safe-state|safe state]].

The BMS does not stay awake to balance. The VCM keeps it awake.

With the 39 Ω resistors of the ST board, balancing takes about 0.1 A from a cell. Ten
hours remove 1 Ah, or 0.8 %. That is enough for slow drift, but not for modules that
start at different levels. Those have to be charged to the same voltage before the
battery is assembled.

# End of charge {#charge-stop}

The voltage where the charger stops is a parameter of the VCM, with a default of
**4.10 V** and a maximum of 4.12 V. The open request at 4.15 V is above both. The VCM
ends the charge when the highest cell of either pack reaches the voltage, or when the
lower charge limit of the two packs has been below 2 A for 10 s. To charge above 4.10 V,
the charge voltage in the [[#voltage-limit|BMS limit]] has to be raised too.

Balancing continues after that while the cable stays connected. The contactors stay
closed, because the DC-DC converter has to supply the 12 V system. The VCM opens them
when the highest cell of both packs is within 5 mV of the lowest, or when the cable is
removed.

The parameter does not change the BMS limit for regeneration. A lower value leaves room
for regeneration from the start of the next drive.

# Packaging

The BMS controller is a bare PCB inside the battery case, which is aluminium
with a gasket. The board is conformal coated and has a cover that keeps tools
and loose leads off it. It is not potted, so it can be measured and repaired.

It does not use the Cinch ModICE enclosure of the [[vcm]]. Cinch publishes no
voltage rating for the header, and Molex describes the MX-150 plug for use up
to 60 V only (PS-33472-000, revision F16). The pack voltage would then need a
second board and a cable between the two.

The cell-monitoring front ends are also bare PCBs, each mounted directly on
its Renault Zoe cell module.

# Microcontroller {#mcu}

Each BMS controller runs on an STM32G491RE, with 512 KB of flash in a 64-pin
package. It is the main MCU of the [[vcm]] in a smaller package. The board uses 41
of its 52 I/O pins, counting reset, the crystal and the debug port. The 48-pin
version has 38. The current schematic has the STM32G491CC, with 48 pins and
256 KB.

The pins and their functions are from ST DS13122 Rev 4, table 12.

| Signal | Pins | Function |
| --- | --- | --- |
| String current, two outputs | PA0, PA1 | ADC1 or ADC2, channels 1 and 2, differential |
| `V_stack`, two outputs | PC0, PC1 | ADC1 or ADC2, channels 6 and 7, differential |
| `V_out`, two outputs | PC2, PC3 | ADC1 or ADC2, channels 8 and 9, differential |
| Safe power | PA2 | ADC1 channel 3 |
| DIAG of the amplifiers | PB1 | Input |
| Contactor switches: positive, negative, precharge | PC6, PC7, PC8 | Output |
| Status of the switches, in the same order | PC10, PC11, PC12 | Input |
| L9963T: NCS, SCK, MISO, MOSI | PA4, PA5, PA6, PA7 | SPI1 |
| L9963T: BNE, TXEN, DIS | PC4, PC5, PB0 | Input, output, open-drain output |
| Second L9963T, not populated: NCS, BNE, TXEN, DIS | PA3, PB11, PA11, PA12 | Output, input, output, open-drain output |
| CAN2: RXD, TXD | PB8, PB9 | FDCAN1, the pins of the [[bootloader]] |
| CAN transceiver: EN, STB_N, ERR_N | PB6, PB7, PD2 | Output, output, input |
| FRAM: NCS, SCK, MISO, MOSI | PB12, PB13, PB14, PB15 | SPI2 |
| Auxiliary contacts: positive, negative | PC9, PA8 | Input |
| Pulse for the auxiliary contacts | PB2 | Output |
| PACK ID | PC13 | Input |
| Crystal, 16 MHz | PF0, PF1 | The frequency that the bootloader expects |
| Debug: SWDIO, SWCLK, SWO, NRST | PA13, PA14, PB3, PG10 | Debug connector |
| Status LED | PB10 | Output |

The remaining pins are spare: PA9, PA10, PA15, PB4, PB5, PC14 and PC15.

- The FRAM is an Infineon FM25V02A on SPI2, the part for every ECU under
  [[parameters#storage]]. It has 100 nF on its supply, a 10 kΩ pull-up on NCS, and WP
  and HOLD on 3.3 V.
- The crystal and the debug connector have the circuit of the [[vcm]].
- PB8 is also the BOOT0 pin. The option bytes have to take the boot selection off
  it when the board is first programmed, as on the VCM.

## Outputs in reset and in the bootloader

A pin of the MCU is high-impedance in reset, apart from the debug pins. PA13, PA15
and PB4 have pull-ups then, and one of those could win over the 100 kΩ pull-down
of a contactor switch. No output of the board is on PA15 or PB4.

| Output | Without firmware | Result |
| --- | --- | --- |
| Contactor switches | Pulled low on the board | Contactors open |
| EN and STB_N | Pulled low in the transceiver | Standby, and the supply stays on |
| DIS | Pulled high on the board | The L9963T sleeps, and the cell boards follow after 2 s |
| Pulse for the auxiliary contacts | Pulled low on the board | Off |
| Status LED | High-impedance | Off |

The bootloader drives only the CAN pins today. It will also drive EN and STB_N, see
[[#transceiver]].

## Auxiliary contacts {#aux-contacts}

The auxiliary contact of the DCNHE250 needs at least 100 mA at 8 V, and carries at
most 2 A (Littelfuse datasheet, Rev 052226). The BMS sends that current only for
the moment it reads the contacts, during the weld check.

- One P-channel FET, a 60 V Si2309CDS, switches the protected 12 V to both contacts.
  Each contact has its own 75 Ω in series, made of two 150 Ω resistors in parallel. Its
  return pin is ground.
- The FET has 47 kΩ from gate to source and 47 kΩ from gate to the 2N7002. The gate
  then gets half the supply. That is 4.5 V at 9 V, where the FET is specified. The
  limit is 20 V (Vishay Si2309CDS datasheet), which is reached at 40 V. The supply
  clamp allows up to 48.4 V, but the gate has this voltage only during the pulse. If
  the FET fails shorted, the 75 Ω still limits the current.
- A closed contact carries 112 mA with 9 V at B+, 150 mA with 12 V and 205 mA with
  16 V.
- PB2 drives the FET through a 470 nF capacitor and a 2N7002 with 100 kΩ from gate
  to ground. The capacitor ends the pulse after 13 to 56 ms, even if the pin stays
  high. The FET is off in reset and in the bootloader.
- At 16 V each resistor takes 1.6 W, or 0.09 J in the longest pulse. A CRCW2512 takes
  about 2.3 W for 56 ms in repeated pulses (Vishay document 20035, 2026-04-14, page 5).
- Each contact goes to its MCU pin through the divider, filter and clamp of the
  VCM's [[vcm-electrical#switch-inputs|switch inputs]].

The firmware sets PB2 high, waits 5 ms, reads both pins and sets PB2 low. The pulse
is valid only when the reading is taken within 10 ms.

| Reading during the pulse | Contactor commanded open | Contactor commanded closed |
| --- | --- | --- |
| Low, the contact is closed | Welded, or the pulse circuit is dead | Normal |
| High, the contact is open | Normal | The contactor did not close, or the lead is broken |

A broken lead looks like an open contactor. The BMS therefore also reads the
contacts while the contactors are closed. [[contactors#aux-contacts]] says when it
reads them and what the VCM does with the result.

## PACK ID

This input is a wire to ground in the front pack and open in the rear pack.

- 100 kΩ pulls the MCU pin up to 3.3 V, and 100 nF filters it.
- A 1N4148W connects the pin to the connector. The cathode of the diode faces the
  connector, which has 10 nF to ground.
- A grounded wire pulls the pin down to about 0.6 V. The pin reads low below 0.99 V.
- The diode blocks 12 V. A short to B+ then does not damage the pin or drain the
  battery while the board sleeps, and the pin reads high.

The firmware waits 50 ms after the start before it reads the pin, because the 100 nF
charges through 100 kΩ. It leaves the internal pull-up and pull-down off.

The BMS reads PACK ID once, when it starts, and keeps the value until it sleeps. A
wire that breaks while the car drives then changes nothing. If the wire is
broken or shorted at the start, both boards take the same identity. One pack's
status is then missing on CAN2, so the VCM does not start to close the contactors,
see [[contactors#waking]].

# Main components {#parts}

The stock is that of JLCPCB on 2026-12-23, from the jlcsearch database, unless another
distributor is named. The figures of the others are from undated pages in a search
index. Check all of it again before ordering.

| Function | Part | Package | Count | JLCPCB stock |
| --- | --- | --- | --- | --- |
| MCU | ST STM32G491RET6 | LQFP64 | 1 | 278 |
| Voltage amplifier | TI AMC3330DWER | SOIC-16 wide | 2 | 4,092 |
| Current amplifier, front pack only | TI AMC3302QDWERQ1, or AMC3302DWER | SOIC-16 wide | 1 | 116, and none |
| Divider, 1 MΩ, 0.1 %, 25 ppm/°C | Viking AR06BTC1004A | 1206 | 10 | 4,126 |
| Divider, 20 kΩ, 0.1 %, 25 ppm/°C | Yageo RT0805BRD0720KL | 0805 | 2 | 89,066 |
| Resistor in the negative leads, 100 kΩ | Vishay CRCW2512100KFKEG | 2512 | 4 | 41 |
| isoSPI transceiver | ST L9963T-TR | SO-16 | 1 | 12. Mouser 3,365 |
| isoSPI transformer | Bourns SM91501AL-E | SMD | 1 | 7. DigiKey 2,954 |
| isoSPI ESD protection | ST USBLC6-2SC6 | SOT-23-6 | 1 | 40,338 on 2026-12-26 |
| Low-side switch | ST VNL5090S5TR-E | SO-8 | 3 | 113. DigiKey 4,485 |
| Diode to each coil and in the supply | Diodes Inc. B3100-13-F | SMC | 4 | 25,801 |
| Coil clamp and supply clamp | SMBJ30CA | SMB | 7 | over 100,000 |
| CAN transceiver | NXP TJA1043T | SO-14 | 1 | 106,627 |
| CAN protection and choke | NUP2105L, TDK ACT1210D-101-2P-TL00 | SOT-23, 1210 | 1 each | 194,337 and 10,120 |
| 5 V converter | TI LMR51610XDBVR | SOT-23-6 | 1 | 5,259 |
| 3.3 V regulator | TI TLV75533PDBVR | SOT-23-5 | 1 | 12,361 |
| FRAM | Infineon FM25V02A-GTR | SOIC-8 | 1 | 2,010 |
| Switch for the auxiliary pulse | Vishay SI2309CDS-T1-GE3 | SOT-23 | 1 | 49,823 |
| Resistor for the auxiliary pulse, 150 Ω | Vishay CRCW2512150RFKEG | 2512 | 4 | 2,270 |
| Debug connector | Tag-Connect TC2030, footprint only | | 1 | |

- AMC3330DWER and AMC3302DWER are the versions without the automotive qualification.
  Their gain, offset, drift, supply current and isolation in the tables of SBASA34B and
  SBASA11B are the same as for the Q1 versions. The footprint is the same too, so
  either version fits.
- The AMC3302DWER had a lead time of three weeks at JLCPCB. The Q1 version was in
  stock. The schematic has the number of the AMC3302DWER, C4990160.
- JLCPCB assembles the surface-mount parts. The connectors are through-hole. They are
  ordered separately and soldered by hand.
- The isoSPI transceiver and its transformer have the least stock. Reserve them at
  JLCPCB before the layout is finished, or have them sourced.
- The VCM has the same low-side switch, CAN protection, choke, converter, regulator
  and debug connector.
- The connectors are under [[#connectors]].

# Current shunt

- Shunt resistor: **BAS-M-R0001-R-5.0**, 100 µΩ
- Isolated amplifier: **AMC3302-Q1**, see [[bms#measurement]]
