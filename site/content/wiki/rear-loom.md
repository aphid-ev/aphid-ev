---
title: Rear loom
category: Wiring
tags: [wiring, electronics]
created: 2026-11-23
---

The rear loom connects the [[vcm|VCM]] to the units in the engine
compartment, to the two battery packs and to the charge inlet.
[[wiring]] explains how to read the drawings.

# 12 V power {#power}

The heavy leads at the 12 V battery: the DC-DC output and its return, the
battery to the primary fuse box and to the ground stud, and the feed of the
rear EV fuse box. See [[LV system#primary-distribution]].

![Harness drawing of the heavy 12 V leads between the battery, the DC-DC, the primary fuse box, the rear EV fuse box and the ground stud](/static/generated/wiring/12v_power_harness.svg#inline "12V power harness")

# Fuse boxes {#fuse-boxes}

The primary fuse box feeds the switches, the front BMS and the interlock,
which runs through the emergency stop to the front pack. Its fourth lead,
to the rear BMS, is on the next drawing.

![Harness drawing of the leads from the primary fuse box to the switch feed splice, the front pack and the emergency stop](/static/generated/wiring/primary_fuse_box_harness.svg#inline "Primary fuse box harness")

The rear EV fuse box has its loads on one drawing and the relay controls and
the sense lead of the OBC/DC-DC on another. The numbers are cavities, see
[[LV system#rear-distribution]].

![Harness drawing of the leads from the rear EV fuse box to the VCM feed splice, the inverter, the EV signal splice, the pump and the fan](/static/generated/wiring/rear_ev_fuse_box_loads.svg#inline "Rear EV fuse box loads")

![Harness drawing of the relay control leads from the VCM to the rear EV fuse box and the sense lead to the OBC/DC-DC](/static/generated/wiring/rear_ev_fuse_box_controls.svg#inline "Rear EV fuse box controls")

# Safe power and lights

The leads from plug B of the VCM to the stop lamps, the reverse light and
the safe power input of the rear pack, and the always-on supply of the rear
BMS from the primary fuse box. The lamps ground to the body where
they sit, on short leads that are not drawn; see [[LV system#grounding]].
The [[waterpump|coolant pump]] and the fan have no lead from the VCM. The
rear EV fuse box feeds them.

![Harness drawing of the rear LV loom from plug B of the VCM and the primary fuse box to the rear pack, the stop lamps and the reverse light](/static/generated/wiring/rear_lv_harness.svg#inline "Rear LV harness")

# VCM, OBC/DC-DC and inverter

EV-CAN runs from the VCM through the [[obc|OBC/DC-DC]] to the
[[inverter]]. Each of the three units has its own ground lead to the
ground stud beside the 12 V battery.
The EV-signal leads run from a splice to the inverter's ignition input and
the IGCT input of the OBC/DC-DC. The VCM's DC-DC enable runs to the OBC/DC-DC. The VCM has
two ground leads and two B+ leads, one for each pin, and the B+ leads meet
at a splice beside plug B.

![Harness drawing of the EV-CAN cables, the DC-DC enable and the EV-signal lead between the VCM, the OBC/DC-DC and the inverter, their ground leads to the ground stud and the VCM feed splice](/static/generated/wiring/powertrain_signal_harness.svg#inline "Powertrain signal harness")

# CAN

Both buses on one drawing, with every hop as its twisted pair except the one
from the front pack to the driver display, which is on
[[Cab loom#display-branch]]. See [[EV-CAN#topology]] and
[[Aphid-CAN#topology]].

![Harness drawing of the twisted-pair CAN cables between the BMS controllers, VCM, OBC/DC-DC and inverter](/static/generated/wiring/can_harness.svg#inline "CAN harness")

# Battery signals

The tunnel cable between the two battery packs carries safe power, Aphid-CAN, the
interlock and ground. The drawing also shows the interlock leads from the
rear pack to the HV junction box and on to the VCM, the rear pack's ground lead to the ground stud and the Aphid-CAN
hop from the rear pack to the VCM. The interlock lead from the emergency
stop into the front pack is under [[#fuse-boxes|Fuse boxes]]. See [[safety#interlock]].

![Harness drawing of the signal leads at the two battery packs: the tunnel cable, the interlock lead, the ground lead and Aphid-CAN to the VCM](/static/generated/wiring/battery_signal_harness.svg#inline "Battery signal harness")

# Charge inlet

The leads from plug B of the VCM to the inlet, the lock and the stop
button, and the CP lead from the inlet to the OBC/DC-DC. The DC-DC enable
is on the powertrain drawing above. See [[obc#inlet]].

![Harness drawing of the leads from plug B of the VCM to the inlet, the lock and the stop button, and the CP lead from the inlet to the OBC/DC-DC](/static/generated/wiring/charge_signal_harness.svg#inline "Charge signal harness")
