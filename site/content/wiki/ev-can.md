---
title: Nissan Leaf EV-CAN
category: Software
tags: [canbus, leaf, pdm, electrical, software]
created: 2024-05-19
---

The EV-CAN network is the main CAN bus used by the donor Nissan Leaf
components. In the Aphid it is CAN1, the OEM powertrain bus that the
[[vcm|DIY VCM]] uses to talk to the [[inverter|traction inverter]] and the
[[obc|Mitsubishi OBC/DC-DC]]. The DIY ECUs use a second bus, CAN2.

# Vehicle buses {#vehicle-buses}

The VCM provides two independent CAN interfaces:

- **CAN1 - OEM powertrain:** connects the VCM, Nissan Leaf inverter, and
  Mitsubishi OBC/DC-DC. The secondary safety processor monitors this bus,
  including outgoing torque requests.
- **CAN2 - DIY vehicle systems:** connects the VCM to the front and rear
  [[bms|BMS]] controllers. The planned [[display]] also uses this bus, and
  the [[#service-socket|service socket]] is on it.

Both buses use twisted pairs. CAN1 runs VCM to OBC/DC-DC to inverter and is
terminated with 120 ohm resistors at the VCM and inverter; the OBC/DC-DC is
an unterminated intermediate node. CAN2 runs VCM to rear BMS to front BMS to
service socket to display and is terminated at the VCM and the display. Neither BMS has a
termination. Both buses run at 500 kbit/s.

## Service socket {#service-socket}

An OBD-2 socket under the dash connects the [[can-usb|CAN/USB interface]] to
CAN2. It has the standard CAN pins: 6 for CAN H, 14 for CAN L, and 4 and 5
for ground. The bus runs through the socket's contacts on its way to the
display, so the socket adds no branch to the bus.

- Pin 16, the 12 V supply of the standard, is empty. The interface takes its
  power from USB, and a reader left in the socket cannot drain the battery.
- CAN1 is not on the socket. A service tool can send only the diagnostic
  requests of the inverter and the update of the VCM monitor there. The VCM
  forwards them in its [[main-firmware#service-mode|service mode]], with the
  contactors open. The tool cannot send a torque request, or anything to the
  OBC/DC-DC.
- The socket is not for generic scan tools. CAN2 has none of the OBD-2
  protocols, and a scan tool sends on `0x7df` and `0x7e0` to `0x7e7`, which
  the [[bootloader#frames|bootloader]] uses. It could disturb a firmware
  update, and its traffic wakes the ECUs. A label on the socket says "CAN2
  service only".

![Pinout of the OBD-2 service socket](/static/generated/wiring/obd_2_socket_pinout.svg#inline "OBD-2 service socket")

## Wiring

![Schematic of CAN1 and CAN2 with the VCM between them and the terminated nodes marked](/static/generated/wiring/can_bus.svg#inline "CAN buses")

The harness drawing of the CAN cables is on the [[Rear loom#can|Rear loom]]
page. The hops from the front pack to the socket and
the display are on
[[Cab loom#display-branch]].

## CAN2 messages {#can2-messages}

CAN2 runs classic CAN at 500 kbit/s with standard 11-bit identifiers. The
messages are defined in
[`crates/can2`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/can2), which has the layout of each one.
An identifier is a base plus the node ID of the sender in the low four bits. Only the live data of the
VCM, from `0x630`, uses those bits for the message:

| Identifier | Message | Sender | Period |
| --- | --- | --- | --- |
| `0x100` | Contactor command | VCM | 10 ms |
| `0x110` + node | BMS status | Each BMS | 10 ms |
| `0x120` + node | BMS measurements | Each BMS | 10 ms |
| `0x200` + node | Cell extremes | Each BMS | 100 ms |
| `0x300` + node | Cell values | Each BMS | 20 ms |
| `0x600` | Vehicle status | VCM | 50 ms |
| `0x610` | Trip status | VCM | 200 ms |
| `0x620` | Fault status | VCM | 200 ms |
| `0x630` | VCM state | VCM | 100 ms |
| `0x631` | VCM motion | VCM | 50 ms |
| `0x632` | VCM accelerator | VCM | 100 ms |
| `0x633` | VCM monitor | VCM | 100 ms |
| `0x634` | VCM voltages | VCM | 200 ms |
| `0x635` | VCM loads | VCM | 200 ms |

[[contactors#can2]] says what the contactor command and the BMS messages
carry, [[display#can]] describes the vehicle and the trip status, and
[[main-firmware#fault-reports]] the fault status. [[main-firmware#live-data]] has the content of the
live data. The identifiers `0x700`
to `0x71f` are for the [[parameters#protocol|parameter protocol]]. The [[bootloader]] and the bus tests use `0x7b0` to `0x7be` and those from `0x7ce`. The lower
identifier goes first when two nodes start to send at the same time, so the
contactor command goes before everything else.

The node IDs are the ones the [[bootloader#node-ids|bootloader]] uses:

| Node ID | Node |
| --- | --- |
| 0 | VCM |
| 1 | Front BMS |
| 2 | Rear BMS |
| 3 | Display |
| 15 | Service tool on the [[can-usb|CAN/USB interface]] |

Every message is eight bytes. Byte 6 has an alive counter that runs from 0
to 15, and byte 7 a CRC-8/AUTOSAR over the identifier and the bytes before
it. All the messages together take about 19 % of the bus, of which the live data of the
VCM is 1.6 %. This is calculated and not measured.

## Sleep and wake on CAN2 {#sleep}

The [[bms|BMS]] controllers and the [[display]] have an always-on 12 V
supply. They sleep while the car is off, and traffic on CAN2 wakes them.
They use the same circuit: a CAN transceiver that stays on the 12 V feed,
listens for traffic and switches on the board's regulator. The part is the NXP
TJA1043, see [[bms#power]]. The board stays on until its MCU puts the
transceiver to sleep.

Any traffic wakes a node, but only valid messages from the VCM or requests
from the service tool on the [[can-usb|CAN/USB interface]] keep it awake.
The time runs from the last of those, or from the start of the node:

| Time without them | The node |
| --- | --- |
| 1 s | Stops sending |
| 5 s | Goes to sleep when its outputs are off and its work is finished |

The BMS controllers send status messages all the time they are in use. If
those kept a node awake, the two controllers would keep each other awake and
drain the 12 V battery. Every node stops sending 4 s before the first one
sleeps, so a late message does not wake a node that has just gone to sleep.
A node that stays awake longer to finish its work does not send.

A node that stays in its bootloader sleeps after 10 minutes instead; see
[[bootloader#sleep]].

The VCM does not wake on CAN2. The key or a charge cable wakes it; see
[[vcm#operating-states]].

# Electrical

As any CAN bus, the EV-CAN network uses a twisted pair for differential
signalling to improve noise immunity.

## Signalling

In the Leaf, EV-CAN uses ISO 11898-1 with 11-bit identifiers and a 500 kbit/s baud rate.

## Topology

A well-functioning CAN bus should have a linear topology with short stubs
sticking out and a 120 Ω termination at each end. The order and
terminations of CAN1 and CAN2 in the Aphid are listed under
[[#vehicle-buses]].

# Data integrity

Some critical frames are protected with both sequence counters and a CRC
checksum (in addition to the CRC built into the CAN frames themselves).

## Sequence counter

The sequence counter just counts up from `0 → 3` continuously.

## CRC checksum

There is a specific Nissan CRC calculation of the first 7 bytes of the
CAN frame stored in the 8th byte. It is a standard CRC8 calculation with
the initial value `0x00` and the polynomial `0x85`.

```rust
fn nissan_crc(data: &[u8]) -> u8 {
    const POLYNOMIAL: u8 = 0x85;
    let mut crc = 0u8;

    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ POLYNOMIAL
            } else {
                crc << 1
            };
        }
    }

    crc
}
```

Over `6E 6E 00 04 03 06 E0` it gives `0x69`. That frame and its CRC come
from dalathegreat's
[Battery-Emulator](https://github.com/dalathegreat/Battery-Emulator),
which talks to real Leaf hardware. The implementation is in
[`crates/ev-can`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/ev-can), tested against that frame and
four others.

# Messages

Here are the messages seen on the EV-CAN network. For more ECU-specific
information see the [[inverter|traction inverter]] page.

`crates/ev-can` has these messages. The two keep-alives, `0x11A` and `0x50B`,
are taken from the first VCM prototype. They and the temperatures in `0x55A`
have not been checked against a real inverter. Bytes marked `???` below are encoded
as the prototype had them and are unverified too.

## `0x11A` and `0x50B` — Keep-alives {#keep-alives}

**Sender:** VCM
**Receiver:** Traction inverter

| ID | Period | DLC |
| --- | --- | --- |
| `0x11A` | 10 ms | 8 bytes |
| `0x50B` | 100 ms | 7 bytes |

The periods and lengths are those of the AZE0 in leaf_can_bus_messages. The
contents are from the first VCM prototype: `0x11A` has a counter from 0 to 255 in
byte 6 and the CRC in byte 7, and `0x50B` has neither. leaf_can_bus_messages
defines no counter or CRC in `0x11A`.

## `0x1D4` — Torque request

**Sender:** VCM
**Receiver:** Traction inverter
**Frequency:** 100 Hz
**DLC:** 8 bytes

**Data:**

| Byte 0 | Byte 1 | Byte 2 | Byte 3 | Byte 4 | Byte 5 | Byte 6 | Byte 7 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ??? | ??? | Torque, upper 8 bits | Torque, lower 4 bits in bits 7-4 | Seq. counter | ??? | ??? | CRC |

**Torque:** signed, 12 bits, `0.25 Nm/bit`. Positive is forward. The low half of
byte 3 is always zero in the Leaf.

> [!WARNING]
> The scale is a published figure and has not been measured on this inverter.
> The car must not drive under its own power before it is.

**Sequence counter:** loops `0 → 3`, in bits 7-6 of byte 4.

**CRC:** see above.

## `0x1DA` — Inverter status

**Sender:** Traction inverter
**Receiver:** VCM
**Frequency:** *TBD* Hz
**DLC:** 8 bytes

**Data:**

| Byte 0 | Byte 1 | Byte 2 | Byte 3 | Byte 4 | Byte 5 | Byte 6 | Byte 7 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DC voltage MSB | DC voltage LSB | Torque, upper 3 bits in bits 2-0 | Torque, lower 8 bits | Speed, upper 8 bits | Speed, lower 7 bits in bits 7-1 | Error in bits 7-2, counter in bits 1-0 | CRC |

**DC voltage:** unsigned `u16`, scale `0.5 V/bit`, as 8Dromeda describes it. The
definition of the AZE0 in leaf_can_bus_messages differs: byte 0 alone, `2 V/bit`.
A measurement on this inverter has to show which is right.

**Speed:** the motor speed, signed, 15 bits, `1 rpm/bit`, positive forward.
Published by both sources and not measured here. The inverter sends `0x7FFF` and
`0x7FFE` in bytes 4 and 5 while the car is turned on. The firmware takes a value
beyond ±16382 rpm as no speed.

**Torque:** what the motor gives, signed, 11 bits, `0.5 Nm/bit`, as the definition of the
AZE0 in leaf_can_bus_messages has it. 8Dromeda describes a current in A in the same
place. The firmware decodes the torque and does not use it.

**Error:** not 0 when the inverter has an error. 8Dromeda names bits 7, 5 and 4, and says
that the inverter then needs a restart. The firmware does not use it yet.

**Counter and CRC:** from leaf_can_bus_messages. The firmware does not check them.

## `0x55A` — Inverter and motor temperatures

**Sender:** Traction inverter
**Receiver:** VCM
**DLC:** 8 bytes

The published sources disagree:

| Byte | AZE0 in leaf_can_bus_messages | 8Dromeda |
| --- | --- | --- |
| 1 | Communication board of the inverter | Motor |
| 2 | Power transistors (IGBT) | Inverter |
| 3 | Driver board of the transistors, only while driving | |
| 4 | Motor | |
| Scale | 0.5 °C/bit | 1 °F/bit |

The firmware takes byte 2 for the inverter and byte 4 for the motor, and does not use them
yet. A measurement on this inverter has to show which bytes and which scale are right.

# References

- Reverse engineering by [8Dromeda](http://productions.8dromeda.net/c55-leaf-inverter-protocol.html).
- GitHub repository [leaf_can_bus_messages](https://github.com/dalathegreat/leaf_can_bus_messages).
