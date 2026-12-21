---
title: Rear loom
category: Wiring
tags: [wiring, electronics]
created: 2026-11-23
---

The rear loom connects the [[vcm|VCM]] to the units in the engine
compartment, to the two battery packs and to the charge inlet.
[[wiring]] explains how to read the drawings.

The fused 12 V feeds, the relay control lines and the interlock leads at the
emergency stop and the inverter are not drawn. The fuse boxes, the
emergency stop and the inverter's interlock pins have no connectors in the
model yet. The
[[LV system]] and [[safety]] schematics show them.

# Safe power and lights

The leads from plug B of the VCM to the stop lamps, the reverse light and
the safe power input of the rear pack. The lamps ground to the body where
they sit, on short leads that are not drawn; see [[LV system#grounding]].
The [[waterpump|coolant pump]] and the fan have no lead from the VCM.

![Harness drawing of the rear LV loom from plug B of the VCM to the rear pack, the stop lamps and the reverse light](/static/generated/wiring/rear_lv_harness.svg#inline "Rear LV harness")

# VCM, OBC/DC-DC and inverter

CAN1 runs from the VCM through the [[obc|OBC/DC-DC]] to the
[[inverter]]. Each of the three units has its own ground lead to the
ground stud beside the 12 V battery.
The EV-signal lead links the inverter's ignition input and the IGCT input
of the OBC/DC-DC. The VCM's DC-DC enable runs to the OBC/DC-DC. The VCM has
two ground leads and two B+ leads, one for each pin, and the B+ leads meet
at a splice beside plug B.

![Harness drawing of the CAN1 cables, the DC-DC enable and the EV-signal lead between the VCM, the OBC/DC-DC and the inverter, their ground leads to the ground stud and the VCM feed splice](/static/generated/wiring/powertrain_signal_harness.svg#inline "Powertrain signal harness")

# CAN

Both buses on one drawing, with every hop as its twisted pair except the one
from the front pack to the driver display, which is on
[[Cab loom#display-branch]]. See [[EV-CAN#vehicle-buses]].

![Harness drawing of the twisted-pair CAN cables between the BMS controllers, VCM, OBC/DC-DC and inverter](/static/generated/wiring/can_harness.svg#inline "CAN harness")

# Battery signals

The tunnel cable between the two battery packs carries safe power, CAN2, the
interlock and ground. The 12 V lead of the driver display runs beside it.
The drawing also shows the interlock lead to the HV junction box, the rear
pack's ground lead to the ground stud and the CAN2 hop from the rear pack to
the VCM. The interlock lead from the emergency stop into the front pack is
not drawn. See [[safety#interlock]].

![Harness drawing of the signal leads at the two battery packs: the tunnel cable, the interlock lead, the ground lead and CAN2 to the VCM](/static/generated/wiring/battery_signal_harness.svg#inline "Battery signal harness")

# Charge inlet

The leads from plug B of the VCM to the inlet, the lock, the stop
button and the OBC/DC-DC. See [[obc#inlet]].

![Harness drawing of the leads between plug B of the VCM, the inlet, the lock, the stop button and the OBC/DC-DC](/static/generated/wiring/charge_signal_harness.svg#inline "Charge signal harness")
