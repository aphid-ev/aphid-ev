---
title: Connector pinouts
category: Wiring
tags: [wiring, electronics]
created: 2026-11-23
---

Each drawing shows a connector face seen from the wire side, above a table
of the conductor on each pin and where it goes. The wiring model has a
face drawing for the connectors below.

# VCM plugs {#vcm}

The two 20-way Molex MX-150 plugs of the [[vcm#io|VCM]]: plug A, black,
above plug B, light grey. A pin that is ganged with another shows both
leads on both rows. See [[VCM requirements#connectors]] for the housing
and terminal part numbers.

![Pinout of the two VCM plugs](/static/generated/wiring/vcm_pinouts.svg#inline "VCM plugs")

# BMS plugs {#bms}

The two 20-way Molex MX-150 plugs of each [[bms#i-o|BMS controller]]: plug A,
black, with the 12 V signals above plug B, light grey, with isoSPI and the
[[bms#measurement-board|measurement board]].
The table shows the conductors in the front pack. The rear pack has the same
pinout and leaves PACK ID, the precharge coil and the current pair open. The
housings and terminals are the VCM's.

![Pinout of the two BMS plugs](/static/generated/wiring/bms_pinouts.svg#inline "BMS plugs")

# Primary fuse box {#primary-fuse-box}

The four-way plug of the small fuses. The pin order is an assumption, see
[[LV system#primary-distribution]].

![Pinout of the primary fuse box plug](/static/generated/wiring/primary_fuse_box_pinout.svg#inline "Primary fuse box plug")

# Rear EV fuse box {#rear-fuse-box}

The box from below. See [[LV system#rear-distribution]] for the cavity
letters of the housing. The table shows what is on each cavity, with the
fuse or relay contact behind it and the jumpers.

![Pinout of the rear EV fuse box](/static/generated/wiring/rear_ev_fuse_box_pinout.svg#inline "Rear EV fuse box")

# Inverter control connector

See [[inverter#connector]] for the housing and terminal part numbers.

![Pinout of the inverter control connector](/static/generated/wiring/inverter_pinouts.svg#inline "Inverter control connector")

# Motor feedback connector

See [[motor#resolver-connector]] for the housing and terminal part numbers.

![Pinout of the motor feedback connector](/static/generated/wiring/motor_pinout.svg#inline "Motor feedback connector")
