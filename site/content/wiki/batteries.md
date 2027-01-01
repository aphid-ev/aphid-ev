---
title: Batteries
category: Electronics
tags: [battery, electronics]
created: 2024-07-01
---

> [!NOTE]
> This page is just a draft — more schematics and diagrams coming.

The battery is split between front and rear enclosures. Each enclosure
contains six Renault Zoe 8s2p cell modules connected in series. The two
48s2p sections are connected in series to form a 96s2p traction pack.

Since the VW Beetle is quite small, the battery is divided into two parts:
a rear battery between the back seat and the rear firewall, and a front
battery in the frunk where the gas tank normally sits.

The pack ties into the rest of the [[HV system]] via the [[contactors]].
Each section is supervised by its own [[bms|BMS]].

# Front battery

The front battery contains positive and negative main contactors, the
manual service disconnect (MSD), the precharge contactor and resistor, and
the current shunt.
Mounting the MSD and precharge hardware with the front pack keeps the
service-isolation point and precharge circuit in the same assembly.

The MSD contains the traction pack's 250 A main fuse. It sits on the
pack's negative leg, between the negative contactor and the pack terminal,
and the [[safety#interlock|HV interlock loop]] passes through it. The
candidate part is described under
[[HV system#battery-string-and-fusing|HV system]].

# Rear battery

The rear battery contains positive and negative main contactors and a current
shunt, but no MSD or precharge hardware. Its enclosure therefore contains only the
six cell modules, BMS electronics, main contactors, the shunt, and their
associated connections.

# Wiring

Each battery has two drawings. The first shows the high-voltage path and the
sense leads to the [[bms#measurement|BMS controller]]. The second shows the
signals of the BMS controller.

![High-voltage schematic of the front battery: six cell modules, the main and precharge contactors, the current shunt, the MSD and the BMS controller](/static/generated/wiring/front_battery.svg#inline "Front battery, high voltage")

![Signal schematic of the front battery: the BMS controller with the contactor coils, the isoSPI chain and the interlock through the MSD](/static/generated/wiring/front_battery_signals.svg#inline "Front battery, signals")

![High-voltage schematic of the rear battery: six cell modules, the main contactors, the current shunt and the BMS controller](/static/generated/wiring/rear_battery.svg#inline "Rear battery, high voltage")

![Signal schematic of the rear battery: the BMS controller with the contactor coils and the isoSPI chain](/static/generated/wiring/rear_battery_signals.svg#inline "Rear battery, signals")

![Schematic of one 8s2p cell module and its monitoring connections](/static/generated/wiring/cell_module.svg#inline "Cell module")

# Current shunt

Each battery has its own shunt. It sits on the negative leg, between the last cell
module and the negative contactor, with its sense pair on the
[[bms#measurement|BMS controller]] of the same battery. The batteries are in series,
so one shunt would be enough to measure the current. With two, each BMS protects its
cells without a measurement over Aphid-CAN, and the two boards are the same. At 250 A each
shunt takes 6 W.

- Shunt resistor: Isabellenhütte **BSS-L100-001**, 100 µΩ. Its measured resistance is in
  the data matrix code on the part, and the BMS corrects with it, see
  [[bms#current-calibration]]. The [[bms#shunt]] section has the mounting and the pins.
- Isolated amplifier: **AMC3302-Q1**
