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

The transceiver needs a sleep mode with a wake receiver on the bus and an
output that switches the board's regulator, such as the NXP TJA1043 or the
TI TCAN1043. The part is not chosen, and the
schematic still has a TJA1042, which cannot do this. The [[display]] board
uses the same part. Its sleep current, tens of microamps
for these parts, is the drain on the 12 V battery while the car is off.

Safe power from the VCM is the supply of the contactor coils. It passes
through the board to the high side of every coil in the pack, and the board
switches the low side. A monitoring input tells the BMS whether safe power
is present.

The board also clamps the voltage that the contactor coils put on safe
power when the VCM cuts it, and the voltage on a low-side switch when the
BMS opens a coil. The VCM has no clamp for this, see
[[vcm-electrical#safe-pwr|SAFE PWR]]. The clamp is not designed yet.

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
| Main | B+, ground, safe power, CAN2, PACK ID, one spare I/O | Molex Micro-Fit 3.0, 10-way |

GMSTB is rated 630 V (III/2). The drawings above show the pins. The order
numbers are not chosen. The main connector has a short stub to the pack's MX-150 signal connector on the battery case.

- A Micro-Fit 3.0 terminal takes wire up to 18 AWG, 0.75 mm² (Molex catalogue,
  43030 series), so the stub and the coil leads are 0.75 mm².
- Ground and safe power have two pins each on the main connector. The rear pack
  [[contactors#closing|closes both contactors at once]], and each coil starts
  at 2.4 A. Distributors list 8.5 A for the terminal and 5 A for a header. The
  Molex product specification has not been checked.
- B+ is not beside or facing safe power. A short there would feed the coils
  past the VCM monitor.
- COIL- is not beside or facing the return pin of the auxiliary contact. If that
  pin is ground, a short there closes the contactor as soon as safe power is on.
- The two 4-way plugs fit in each other's headers, so they need labels. If they
  are swapped in the front pack, the negative contactor stays open during
  precharge. `V_out` then stays at 0 V and the precharge fails.
- The isoSPI and precharge plugs must not fit in each other's headers.
- The isoSPI pair is isolated, but it runs between the modules, so damaged
  insulation there can put it at pack voltage. Its connector is on the
  high-voltage side of the board.
- PACK ID tells the board which pack it is in. The wiring in the front pack
  ties it to ground, and the rear pack leaves it open. The input has to
  withstand 12 V.
- Nothing is wired to the auxiliary contact pins yet, see
  [[contactors#main-contactors]].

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

# Current and voltage measurement {#measurement}

The BMS controller measures the current and both voltages itself, on the
high-voltage side of its board. Isolated amplifiers send the signals to the
ADC of the microcontroller on the 12 V side. The rear board is built without
the current channel. The circuits are not designed in detail yet.

| Channel | Part | Input |
| --- | --- | --- |
| String current | AMC3302-Q1 | ±50 mV from the shunt, which is ±500 A |
| `V_stack` | AMC3330-Q1 | ±1 V from a divider |
| `V_out` | AMC3330-Q1 | ±1 V from a divider |

Each amplifier has reinforced isolation and makes its own isolated supply.
`V_stack` and `V_out` have separate channels because STACK- and OUT- are at
different potentials while the negative contactor is open. `V_out` can be
about -200 V, and the amplifier measures negative voltages too.

A blown fuse or a broken lead reads 0 V, because the divider then has no
voltage across it:

- On `V_stack`, the BMS finds it by comparing with the sum of the cell
  voltages.
- On `V_out`, the BMS can find it only while the pack is closed. It then
  stores the fault, see [[contactors#broken-v-out-lead]].

A dead isolated supply must read as unknown, never as 0 V. The input circuit
for that is not designed yet.

## Fuses

STACK+, STACK-, OUT+ and OUT- each have a surface-mount fuse on the board. The
first choice is the Eaton 3250HVA, 1000 V DC with 10 kA breaking capacity. A
blown fuse means a new BMS board. The fault current of the pack has to be
checked against the 10 kA.

The main fuse does not protect against a short from STACK+ to STACK-, because
it is on the other side of the negative contactor. The leads between the
busbars and the board's fuses have no protection. The board therefore sits
beside the shunt and both contactors, and each lead is too short to reach
another potential or the case if it comes loose.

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
table 3. They have to be checked against the standard itself. The conformal
coating does not reduce them.

The same distances apply to the isoSPI pair and its connector. The amplifiers
have at least 8 mm creepage across the package, so the board has a slot under
each of them.

## Placement

![Placement sketch of the BMS board with the high-voltage side, the isolation barrier and the 12 V side](/static/images/bms_placement.png "Placement of the BMS board, top side")

The outline of about 110 mm by 150 mm and the sizes of the parts are
estimates. The batteries are not designed yet, so they can be made to fit the
board.

- The barrier is a straight line across the board. Only the amplifiers and the
  isoSPI transformer cross it.
- Each voltage circuit runs in one direction from the connector through the
  fuses and the divider to the amplifier. The shunt circuit has a filter and
  no fuse.
- The programming header and the test points are at the edge farthest from the
  pack voltage. Firmware work on the bench is done with the pack voltage and
  shunt plugs out.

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

# Microcontroller

Each BMS controller runs on an STM32G491CE with 512 KB of flash, the same
part as the [[vcm]] main MCU. The current schematic has the STM32G491CC,
the 256 KB version in the same package.

# Current shunt

- Shunt resistor: **BAS-M-R0001-R-5.0**, 100 µΩ
- Isolated amplifier: **AMC3302-Q1**, see [[bms#measurement]]
