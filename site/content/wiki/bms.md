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

The board has the same 40-position ModICE ME-MX header as the [[vcm#io|VCM]],
with two 20-way Molex MX-150 plugs. The front and the rear pack have the
same board and the same pinout. The [[pinouts#bms|connector pinouts]] page
has the drawing of both plugs.

## Low-voltage plug {#plug-a}

Plug A, black, has everything at 12 V: the supply, CAN2, safe power, the
contactor coils, the auxiliary contacts and one spare I/O.

- No COIL- pin is beside or facing ground or another COIL- pin. A short
  between two such pins closes no contactor.
- B+ is away from SAFE PWR and the COIL+ pins. A short there would feed the
  coils past the VCM monitor.
- PACK ID tells the board which pack it is in. The wiring in the front pack
  ties it to ground, and the rear pack leaves it open. SAFE PWR is beside
  it, so the input has to withstand 12 V.
- Each contactor has a pair of pins for an auxiliary contact. Nothing is
  wired to them, see [[contactors#main-contactors]].

## High-voltage plug {#plug-b}

Plug B, light grey, has everything at pack voltage and the isoSPI pair to
the cell modules. The isolation barrier of the board runs between the two
plugs. The isoSPI pair is isolated, but it runs between the modules, so a
damaged insulation there can put it at pack voltage. It is on this plug to
keep it away from the 12 V side. The other pins are:

- A sense pair for the current shunt.
- A voltage sense pair on the cell stack, before the contactors.
- A voltage sense pair on the pack's output terminals, after the
  contactors.

Up to about 400 V is across the open positive contactor of the front pack
just before precharge: 200 V from its own cells and 200 V from the rear
pack. The voltage across the front pack's output terminals is then about
-200 V. The measuring input has to withstand that, and the BMS reports it as
0 V. See [[contactors#measurements]].

Pins at different potentials are at least 7 mm apart, centre to centre. The
pins of the header are 3.5 mm apart in a row, and the rows are 4 mm apart
(Cinch drawing 581 01 40 011). The voltage ratings of the header and the
MX-150 plug are not confirmed.

Only eight of the 20 positions are used. The other 12 pins are pulled from
the header and the holes sealed, and the board has no holes or copper for
them. A header with all its pins does not fit the board. The same 12
cavities of the plug are blocked from the mating side, so the plug does not
fit a VCM, where it would put pack voltage on the lamp and LED outputs.

## Measurements

The BMS reports both voltages on CAN2. They agree once precharge is
complete, and the VCM takes that decision from them; see
[[contactors#closing]]. A voltage on the output terminals while only one
contactor of the pack is closed shows that the other one has welded.

Both packs wire the two voltage sense pairs. The current shunt is in the
front pack, so only the front BMS uses its shunt input. The packs are in
series, so that one shunt measures the current of the whole string, and the
front BMS reports it on CAN2.

The precharge contactor is in the front pack, on the front BMS's third
output. Every board has the third output, and the rear BMS leaves it
unused.

# Packaging

The pack-level BMS controllers are enclosed ECUs. The cell-monitoring front
ends are an exception: each is a bare PCB mounted directly on its Renault
Zoe cell module rather than housed in a separate ECU enclosure.

The VCM, front BMS controller, and rear BMS controller use Cinch ModICE
enclosures with Molex MX-150 connectors. This packaging convention applies
to the enclosed DIY ECUs; it does not apply to the bare cell-monitoring
PCBs mounted on the battery modules.

# Microcontroller

Each BMS controller runs on an STM32G491CE with 512 KB of flash, the same
part as the [[vcm]] main MCU. The current schematic has the STM32G491CC,
the 256 KB version in the same package.

# Current shunt

- Shunt resistor: **BAS-M-R0001-R-5.0**
- Isolated ADC: **AMC3306M05**
