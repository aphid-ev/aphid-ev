---
title: Parameters
category: Firmware
tags: [software, canbus, vcm, bms]
created: 2026-12-22
---

A parameter is a value that can be changed without new firmware, such as
the pedal calibration of the [[vcm|VCM]] or the cell limits of the
[[bms|BMS]]. This page specifies how the ECUs define and store their
parameters, and the protocol that the manager app uses to read and write
them on Aphid-CAN. `crates/parameters` implements it. The VCM main application is the
only one that uses it so far. The [[manager#command-line|command line]] of the manager can read,
write and save them.

The VCM main application and both BMS controllers have parameters. The
[[display]] has none, and neither has the VCM supervisor, see
[[Supervisor firmware#fixed-limits]].

# Parameter table {#table}

There is one table for each kind of ECU, in a shared crate. The firmware
and the manager app are built from the same table. It gives each parameter:

| Field | Content |
| --- | --- |
| ID | 16 bits, unique in the ECU |
| Name | Text for the app |
| Unit | Such as mV, mA or 0.01 % |
| Type | `bool`, `u32` or `i32` |
| Default, minimum and maximum | In the type of the parameter |
| Write access | Always, only in the safe state, or never because the ECU measures the value |
| Storage | Saved, or live |

A table can also have a rule for values that have to fit together, such as a
speed limit that has to start below its end.

Only IDs and values go over the bus. The app takes the name, the unit and
the bounds from its own copy of the table. The ECU checks every write
against the table in its firmware, whatever the app has checked.

An ID keeps its meaning for good. When a parameter is removed, or its type
or unit changes, the new parameter gets a new ID and the old one is never
used again.

A live parameter is one that the ECU itself changes and stores, such as the
[[main-firmware#odometer|odometer]] of the VCM. Saving, loading and restoring the defaults leave
it alone.

## Safe state {#safe-state}

Some parameters can only be written in the safe state of the ECU. The table of
the ECU says which. The other parameters can be written at any time.

| ECU | Safe state |
| --- | --- |
| VCM | Every contactor open |
| BMS | Every contactor of its pack open |

## Parameters of the VCM {#vcm-parameters}

[[main-firmware#driving-parameters]] lists them. Most of them can be written
while the car drives, so that a passenger can tune how it feels. The pedal
calibration and the restore of the defaults need the safe state, see
[[main-firmware#tuning]].

The [[main-firmware#odometer|odometer]] is a live parameter of the VCM. It can be
written while the car stands still, whatever the contactors do. Otherwise the VCM
refuses it with status 4.

## Parameters of the BMS {#bms-parameters}

The table of the BMS does not exist in code yet. The [[bms]] page has the planned
parameters with their start values:

- [[bms#current-calibration|Gain of the current]], one for the shunt in each pack
- [[contactors#aux-contacts|Check of the auxiliary contacts]], on or off
- [[bms#soc-parameters|State of charge]]
- [[bms#current-limits|Current limits]], with the resistance at five temperatures
- [[bms#balancing-parameters|Balancing]], with those of the VCM
- [[safety#cell-protection|Open requests and trips]]

The offset of the current is not a parameter. The BMS measures it every time the
contactors are open. The charge voltage and the times of the
[[bms#charge-stop|end of a charge]] are parameters of the VCM.

# Protocol {#protocol}

The service tool is the only node that sends requests. It sends one at a
time and waits for the answer. When no answer comes, it sends the same
request again. Every request is safe to repeat.

| Identifier | Frame | Sent by |
| --- | --- | --- |
| `0x700` + node | Request | Service tool |
| `0x710` + node | Answer | The ECU with that [[bootloader#node-ids|node ID]] |

Requests and answers are eight bytes. An ECU ignores a frame of another
length. Values of more than one byte are big-endian.

| Byte | Content |
| --- | --- |
| 0 | Command |
| 1 to 2 | Parameter ID |
| 3 | 0 in a request, the status in an answer |
| 4 to 7 | Value. An `i32` is in two's complement, and a `bool` is 0 or 1 |

An answer repeats the command and the ID of its request. Bytes that a
command does not use are 0.

## Commands {#commands}

| Code | Command | Request | Answer |
| --- | --- | --- | --- |
| 0 | Info | | Byte 1: protocol version. Byte 2, bit 0: unsaved changes. Bytes 4 to 7: fingerprint |
| 1 | Read | ID | The value in use |
| 2 | Write | ID and value | The value now in use |
| 3 | Save | | Sent when the values are stored |
| 4 | Restore defaults | | Sent when the defaults are in use |
| 5 | Firmware version | | Bytes 4 to 6: major, minor and patch |
| 6 | Measure | ID | The value that was measured, which is now in use |
| 7 | Log info | | Bytes 1 to 2: how many entries the log can hold. Bytes 4 to 7: number of the newest entry, 0 for an empty log |
| 8 | Read log entry | Byte 1: word of the entry. Byte 2: its place in the log | The word |
| 9 | Clear log | | Sent when the log is empty |

- **Write** changes the value in RAM. The application uses it from its next
  [[firmware#step|step]], and it is lost when the ECU sleeps or resets
  unless it is saved.
- **Save** stores every saved parameter. It is allowed at any time.
- **Restore defaults** also changes only the values in RAM. It needs the
  safe state.
- **Firmware version** is the version in the image header of the running
  application. It is a command and not a parameter, so an app with any
  table can read it, and a release does not change the fingerprint.
  The supervisor of the VCM is not on Aphid-CAN, so the main MCU answers for its node ID.
  It answers this command with the version that the supervisor reports, and refuses
  every other as unknown. It gives no answer while it does not hear the supervisor,
  for example because the two have different [[firmware#version|link versions]].
- **Measure** sets a parameter to what the ECU measures at that moment, such as
  the rest position or the full position of the pedal. It is the only way to change such a parameter,
  so a value that nobody has measured is never in use. Like a write it changes
  only the value in RAM. It needs the safe state.
- **Log info**, **Read log entry** and **Clear log** are for the
  [[main-firmware#fault-log|fault log]] of the VCM. Another ECU answers that it does
  not know the command. Clear log is refused while the car moves or its speed is
  not known.

The protocol version is 1.

## Reading the fault log {#read-log}

The entries have numbers from 1, and a new one gets the next number. The log of the VCM holds 128
entries. The place of an entry is its number modulo 128, so entry 300 is in place 44. An
entry keeps its place, so a new fault does not move the others.

An entry has five words of four bytes, and each request reads one:

| Word | Content |
| --- | --- |
| 0 | Number of the entry |
| 1 | Byte 4: code of the [[faults|fault]]. Byte 5: node ID of the BMS in bits 7 to 4 and its reason in bits 3 to 0, or 0 for none. Bytes 6 to 7: speed in 0.1 km/h, `0xffff` when it was not known |
| 2 | Number of the wake |
| 3 | Time since the wake in ms |
| 4 | Odometer in metres, `0xffffffff` when it was not known |

The bytes in the table are those of the answer.

1. Ask for the log info. The log has the newest entry and up to 127 before it.
2. Read the five words of each entry, the newest first.
3. Read word 0 again after the other four. If the number is another one, a new fault has replaced the
   entry during the reading.

An entry that is damaged is refused with status 9, and the others can still be read. A word or a
place that the log does not have is refused with status 3. The VCM answers at most one request in
each step of 10 ms, so the 768 requests for a full log take 8 s or more.

## Status {#status}

A request that is refused changes nothing. The value in the answer is then
0.

| Code | Meaning |
| --- | --- |
| 0 | OK |
| 1 | Unknown command |
| 2 | Unknown parameter |
| 3 | Outside the bounds |
| 4 | Not in the safe state |
| 5 | The values could not be stored |
| 6 | The value does not fit together with that of another parameter |
| 7 | The parameter can only be measured |
| 8 | The parameter cannot be measured, or not now |
| 9 | The ECU does not know the value, such as an odometer that it could not load or a damaged entry of the log |

Each write is checked against the values in use, so the order can matter. To
raise both ends of a speed limit, raise the end first. The app does not sort the
writes. When it writes a [[manager#backup|file]] back, it tries a value with status 6 again after the others.

## App and firmware of different versions {#versions}

The app compares the version of each ECU with the [[manager#firmware|firmware inside the app]]. Without
firmware for that ECU it compares with its own version. It offers an update and never forces one.

| ECU compared with the app | What the app does |
| --- | --- |
| Same version | Everything |
| Same version, another fingerprint | Everything. It shows the ECU as a development build |
| Older, same major version | Everything. It offers an update and marks the parameters that the ECU does not have |
| Newer, same major version | Everything that it knows. It suggests a newer app |
| Older, another major version | Only the plain list of parameters, without live data or guided procedures. It urges an update of the ECU |
| Newer, another major version | Only the plain list of parameters. It urges an update of the app |
| In its bootloader | Offers to flash it |

Below 1.0.0 the minor version counts as the [[aphid-can#changes|major version]]. The app warns when the
ECUs in the car do not have the same major version as each other.

The units share only the major version with the app. An app without firmware for an ECU therefore cannot
tell for sure that a newer version exists. "Older" then means that there may be one.

An ECU is safe to configure in every row. The ID of a parameter keeps its meaning for good, and the ECU
checks each write against its own table.

The fingerprint is a CRC-32 over every parameter's ID, type, unit, default,
bounds, write access and storage. The name is not part of it. When it
differs from the app's own, the app was built from another table. The app can only compare it for an ECU
that has a table.

A new parameter is a compatible change, so it does not raise the major version.

The CRC-32 is the one that zlib and Ethernet use. It covers these bytes for
each parameter, in ascending order of the IDs:

| Bytes | Content |
| --- | --- |
| 2 | ID |
| 1 | Type: 0 for `bool`, 1 for `u32`, 2 for `i32` |
| 1 | Length of the unit in bytes |
| Length | Unit, in UTF-8 |
| 4, 4 and 4 | Default, minimum and maximum. A `bool` has the bounds 0 and 1 |
| 1 | Write access: 0 for always, 1 for only in the safe state, 2 for only measured |
| 1 | Storage: 0 for saved, 1 for live |

A rule between parameters is not part of the fingerprint.

The app can still be used. A parameter that the firmware does not have
answers with status 2. A parameter that only the firmware has does not show
in the app. A value outside the bounds of the firmware answers with
status 3.

# Storage {#storage}

Each ECU has an FRAM for its parameters. The flash of the MCU was rejected:

- The [[bootloader]] erases the whole application region in an update, and
  the parameters would go with it.
- An erase can stop the MCU for tens of milliseconds.
- An FRAM has no practical limit on the number of writes. It can also hold
  values that change all the time, such as the state of charge.

The VCM, the BMS and the display use the same part, an Infineon FM25V02A. It has
32 KB on SPI and runs from 2.0 to 3.6 V. Its ID, `7F7F7F7F7F7FC22208`, tells the ECU
that the chip is connected (Infineon 001-90865 Rev. G, table 6). The smaller FM25CL64B
was not checked for an ID.

The FRAM holds two copies of the parameters. A copy is, with numbers
big-endian:

| Bytes | Content |
| --- | --- |
| 4 | Sequence number, one more than in the copy before it |
| 2 | Number of parameters |
| 2 and 4 for each | ID and value |
| 4 | The same CRC-32 as in the [fingerprint](#versions), over all bytes before it |

The place of each copy and the space reserved for it stay the same in every
version of a firmware. Otherwise a new version does not find the values that
an old one saved.

A save writes over the older copy and then reads it back to check it. If
the power fails during a save, the other copy is still valid.

At start the ECU loads the newest valid copy:

- A stored ID that the firmware does not have is skipped.
- A parameter that is not in the copy gets its default.
- A stored value outside the bounds is replaced by the default, and the ECU
  reports it.
- Stored values that do not fit together are all replaced by the defaults, and
  the ECU reports it.

An FRAM is blank when both copies are only `0x00` or only `0xff`. That is
normal on a new board, and the ECU runs on its defaults. When the FRAM does
not answer, or holds only damaged copies, the ECU also runs on its defaults
and reports a fault.

The VCM closes no contactor after any of these reports, so the car never drives
with a wrong pedal calibration or a wrong speed. The driver sees the
[[faults#main|fault]] "Parameters not loaded". Check every value with the service
tool, save, and let the VCM sleep and wake again.

When the power fails during the very first save, the FRAM is damaged and not
blank. The ECU reports the fault until the values are saved again.

## Other stored values {#stored-values}

The FRAM of the VCM holds:

| Value | Bytes in the FRAM | Written | When it is missing or damaged |
| --- | --- | --- | --- |
| Parameters | 0 to 1023 | On a save | See above |
| [[main-firmware#odometer|Odometer]] | 1024 to 1055 | Each metre | The reading is unknown |
| Number of the wake | 1056 to 1087 | At each start | The number goes on from the last entry of the log |
| [[main-firmware#fault-log|Fault log]] | 2048 to 6143 | When a fault latches | The entry is skipped |

The odometer and the number of the wake have two copies of 16 bytes each. ID 1 is the reading in
metres, or the number.

The log has 128 places of 32 bytes. An entry is the five words under [[#read-log]] and a CRC-32 over
them, all big-endian. The last 8 bytes of a place are not used. There is only one copy of an entry, so
a loss of power during a write damages that entry and no other.

The FRAM of a BMS also holds values that are not parameters. `bms-control` has their formats.
The BMS does not use its parameters yet and runs on the defaults.

| Value | Bytes in the FRAM | Written | When it is missing or damaged |
| --- | --- | --- | --- |
| Parameters | 0 to 2047 | On a save | See above |
| Broken `V_out` lead, see [[contactors#broken-v-out-lead]] | 2048 to 2111 | When the fault is found | `V_out` is reported as unknown |
| State of charge, variance and `V_slow`, see [[bms#soc-start]] | 2112 to 3391 | Once a second | The filter starts from the cell voltages |

Each value has its own place, which stays the same in every version of the firmware. The
parameter commands do not read or write the broken lead or the state of charge.

All of them except the fault log use the same format as the parameters, so a loss of power during a write leaves the copy
before it.

The broken lead has two copies of 32 bytes. ID 1 is 1 for an intact lead and 2 for a broken one. A
blank FRAM, as on a new board, stands for an intact lead. The BMS writes nothing until it finds a
fault, so a loss of power during that first write leaves a damaged FRAM and an unknown `V_out`.
In an FRAM of only zeros, a write that stops within its first three bytes changes nothing.

The state of charge has two copies of 640 bytes. ID 1 is `V_slow` in volts. IDs 2 and 3 are the state
of charge and the variance of the first cell at the pack negative, both from 0 to 1. The other 47
cells follow in order. The value of each is the bits of an `f32`. A copy with a missing value, a
state of charge or a variance outside 0 to 1, or a value that is not a number counts as damaged.

The FRAM is specified for 10^14 cycles of reading or writing. One write a second, with the reads
that belong to it, uses each byte at most four times a second, so this limit does not matter. A write
moves about 2,500 bytes on SPI, which takes 1.1 ms at the 18 MHz that the VCM and the BMS use.
That fits in a step of 10 ms. The time for the CRC has not been measured.
