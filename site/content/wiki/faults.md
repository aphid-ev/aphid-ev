---
title: Fault codes
category: Firmware
tags: [vcm, safety, software]
created: 2027-01-01
---

This page lists every fault that the [[vcm|VCM]] can find, with the most probable cause first. A
fault stays latched until the next key cycle. [[safety#fault-reactions]] describes what the car does
about each one, and [[main-firmware#fault-reports]] how the faults are sent on Aphid-CAN. The VCM also keeps
the last 128 faults in a [[main-firmware#fault-log|log]].

The tables are generated from
[`crates/aphid-can`](https://github.com/aphid-ev/aphid-ev/blob/main/crates/aphid-can/src/fault.rs), where the
[[display]] and the service tool will take the texts from too. A code
keeps its meaning in every version of the firmware, and the code of a removed fault is not used
again.

# Main processor {#main}

The main processor of the VCM finds these faults, from its own inputs and from what the
[[bms|BMS]] and the [[inverter]] report. For "BMS blocked", "BMS asked to open" and "BMS tripped", the
fault report also says which BMS it was and the reason that it gave.

![[generated/faults-main.md]]

# Supervisor {#supervisor}

The [[Supervisor firmware#faults|supervisor]] finds these faults on its own and tells the main processor. An
open interlock loop normally gives one fault from each of them, because each reads the loop at an
input of its own. If only one of the two appears, look at that input first.

![[generated/faults-supervisor.md]]
