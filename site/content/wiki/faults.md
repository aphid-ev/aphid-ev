---
title: Fault codes
category: Firmware
tags: [vcm, safety, software]
created: 2027-01-01
---

This page lists every fault that the [[vcm|VCM]] can find, with the most probable cause first. A
fault stays latched until the next key cycle. [[safety#fault-reactions]] describes what the car does
about each one, and [[main-firmware#fault-reports]] how the faults are sent on CAN2. The VCM also keeps
the last 128 faults in a [[main-firmware#fault-log|log]].

The texts are the same as in
[`crates/can2`](https://github.com/aphid-ev/aphid-ev/blob/main/crates/can2/src/fault.rs), where the
[[display]] and the service tool will take them from. A host test fails when the two differ. A code
keeps its meaning in every version of the firmware, and the code of a removed fault is not used
again.

# Main processor {#main}

The main processor of the VCM finds these faults, from its own inputs and from what the
[[bms|BMS]] and the [[inverter]] report. For "BMS blocked", "BMS asked to open" and "BMS tripped", the
fault report also says which BMS it was and the reason that it gave.

| Code | Fault | What the VCM has seen | Probable causes |
| --- | --- | --- | --- |
| 1 | Interlock open | The main processor of the VCM reads the high voltage interlock loop as open. | The emergency switch is pressed. The service disconnect of the front pack is pulled. A high voltage connector or enclosure is open. A wire or the fuse of the loop is broken. |
| 2 | Monitor lost | The main processor of the VCM got no valid message from the monitor for 100 ms, or none within 1 s after the VCM woke. | The monitor has reset or stopped. The main processor has reset while the supply of the contactor coils was on. The monitor ignores it until the next key cycle. The monitor has no working firmware. |
| 3 | Inverter lost | The inverter stopped sending its status on EV-CAN for 100 ms. | The inverter has lost its 12 V supply. A wire of EV-CAN is broken or shorted. |
| 4 | Front BMS lost | The BMS of the front pack stopped sending on CAN2 for 100 ms. | The BMS has reset or lost its 12 V supply. A wire of CAN2 is broken or shorted. |
| 5 | Rear BMS lost | The BMS of the rear pack stopped sending on CAN2 for 100 ms. | The BMS has reset or lost its 12 V supply. A wire of CAN2 is broken or shorted. |
| 6 | Front BMS missing | The BMS of the front pack did not report within 500 ms after the VCM woke, or it was still blocked then. | The BMS has no 12 V supply. A wire of CAN2 is broken or shorted. The BMS has no valid measurements. |
| 7 | Rear BMS missing | The BMS of the rear pack did not report within 500 ms after the VCM woke, or it was still blocked then. | The BMS has no 12 V supply. A wire of CAN2 is broken or shorted. The BMS has no valid measurements. |
| 8 | BMS blocked | A BMS stopped following the contactor commands while the contactors were closed or closing. | The BMS has reset. The contactor commands did not reach the BMS on CAN2. The front pack was told to close without precharge. |
| 9 | Contactor supply lost | A BMS lost the supply of the contactor coils while the contactors were closed or closing. The monitor of the VCM switches that supply. | The monitor has cut the supply. It then reports a fault of its own. The wire of the supply is broken or shorted. |
| 10 | Contactor supply missing | A BMS did not see the supply of the contactor coils within 100 ms after the VCM asked its monitor for it. | The accelerator pedal was pressed, or its home switch did not close. The wire of the supply is broken or shorted. |
| 11 | Contactor supply stuck on | A BMS or the main processor of the VCM saw the supply of the contactor coils while it should be off. | The switch of the supply in the VCM is damaged. The wire of the supply is shorted to 12 V. |
| 12 | Welded contactor | A contactor is closed while it should be open. There may be high voltage at the terminals of the packs. | A contactor has welded, for example after an open under load. The BMS cannot read the auxiliary contacts. |
| 13 | Precharge failed | The voltage of the inverter did not rise as it should in three attempts to precharge it. | The high voltage bus is shorted or has a load on it. The precharge contactor or its resistor is broken. A high voltage cable or fuse is open. |
| 14 | Pack output voltage wrong | The voltage at the terminals of a closed pack was more than 5 V from the voltage of its cells. | A contactor did not close. A contactor or a connection has a high resistance. |
| 15 | Pack voltage unknown | A BMS did not know a voltage of its pack that the VCM needs for a check. | The lead that measures the output of the pack is broken. The BMS remembers this until the service tool clears it. The voltage measurement of the BMS has failed. |
| 16 | Cell sum wrong | The measured voltage of a pack did not agree with the sum of its cells before a close. | A lead of the voltage measurement is broken. The BMS measures a cell wrong. |
| 17 | Voltages disagree | The inverter and the two BMS measured voltages more than 20 V apart for 1 s while the contactors were closed. | One of the three measures wrong. |
| 18 | Auxiliary contact open | The auxiliary contact of a closed contactor reads as open. | The lead of the auxiliary contact is broken. |
| 19 | Accelerator fault | The main processor of the VCM read a signal of the accelerator or its supply outside the limits for 100 ms. | A wire or the connector of the accelerator sensor is broken or shorted. The accelerator sensor is damaged. |
| 20 | Pedal switch closed | The home switch of the accelerator pedal was closed for 1 s while the sensor said that the pedal was pressed. | The lever has moved on the sensor shaft. The two signals of the sensor are shorted together. The wire of the switch is shorted to ground. |
| 21 | Pedal switch open | The home switch of the accelerator pedal was open for 1 s while the sensor said that the pedal was released. | The wire of the switch is broken. |
| 22 | Brake switches disagree | One brake switch was closed and the other open for 1 s. | A brake switch is stuck or damaged. The wire of a brake switch is broken. |
| 23 | Gear lever fault | The switches of the gear lever gave a reading that is not possible for 100 ms. The lever is ignored. | A wire of the gear lever is broken. A switch of the gear lever is damaged. |
| 24 | BMS asked to open | A BMS asked the VCM to open the contactors to protect its cells. | A voltage, a temperature or the current passed a limit, or a measurement was lost. The reason of the BMS says which. |
| 25 | BMS tripped | A BMS opened its contactors by itself to protect its cells. | A short circuit on the high voltage bus. The lead of the current shunt is broken. The VCM did not open the contactors when the BMS asked for it. |
| 26 | Parameters not loaded | The VCM could not use all of its saved parameters, and runs on default values. | New firmware does not accept a saved value. The power was lost during the first save. The FRAM of the VCM is damaged or does not answer. |

# Monitor {#monitor}

The [[Monitor firmware#faults|monitor]] finds these faults on its own and tells the main processor. An
open interlock loop normally gives one fault from each of them, because each reads the loop at an
input of its own. If only one of the two appears, look at that input first.

| Code | Fault | What the VCM has seen | Probable causes |
| --- | --- | --- | --- |
| 64 | Monitor interlock open | The monitor of the VCM read the high voltage interlock loop as open, and cut the supply of the contactors. | The emergency switch is pressed. The service disconnect of the front pack is pulled. A high voltage connector or enclosure is open. A wire or the fuse of the loop is broken. |
| 65 | VCM main processor lost | The monitor of the VCM got no valid message from the main processor for 100 ms, and cut the supply of the contactors. | The main processor has reset or stopped. |
| 66 | Torque request lost | The monitor of the VCM saw no new torque request on EV-CAN for 100 ms, and cut the supply of the contactors. | A wire of EV-CAN is broken or shorted. The main processor of the VCM has an error in its software. |
| 67 | Accelerator signal fault | The monitor of the VCM read a signal of the accelerator outside its limits, or two signals that do not agree, for 100 ms. | A wire or the connector of the accelerator sensor is broken or shorted. The accelerator sensor is damaged. |
| 68 | Accelerator supply fault | The monitor of the VCM read the supply of the accelerator sensor outside 4.5 V to 5.5 V for 100 ms. | The supply is shorted to ground or to 12 V. |
| 69 | Torque request too high | The main processor of the VCM asked for more torque than its monitor allows for the pedals. | The two processors read a brake switch or the pedal differently, because of a bad connection. The main processor of the VCM has an error in its software. |
| 70 | Direction changed in motion | The main processor of the VCM changed the direction while the monitor saw the car move. | The main processor of the VCM has an error in its software. |
| 71 | Stop ignored | The main processor of the VCM did not stop the car when its monitor asked for it, and the monitor cut the supply of the contactors. | The main processor of the VCM has an error in its software. |
