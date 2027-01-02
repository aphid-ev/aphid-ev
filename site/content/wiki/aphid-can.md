---
title: Aphid-CAN
category: Software
tags: [canbus, vcm, bms, display, electrical, software]
created: 2027-01-01
---

Aphid-CAN is the CAN bus between the DIY ECUs. It connects the [[vcm|VCM]] to the front and
rear [[bms|BMS]] controllers and the [[display]], and the [[#service-socket|service socket]]
is on it. The inverter and the OBC/DC-DC are on a bus of their own, [[EV-CAN]], and only the VCM is on both.

# Topology {#topology}

The bus is a twisted pair that runs VCM to rear BMS to front BMS to service socket to
display. It is terminated with 120 ohm resistors at the VCM and the display. Neither BMS has a
termination. It runs at 500 kbit/s.

![Schematic of EV-CAN and Aphid-CAN with the VCM between them and the terminated nodes marked](/static/generated/wiring/can_bus.svg#inline "CAN buses")

The harness drawing of the CAN cables is on the [[Rear loom#can|Rear loom]]
page. The hops from the front pack to the socket and
the display are on
[[Cab loom#display-branch]].

# Service socket {#service-socket}

An OBD-2 socket under the dash connects the [[can-usb|CAN/USB interface]] to
Aphid-CAN. It has the standard CAN pins: 6 for CAN H, 14 for CAN L, and 4 and 5
for ground. The bus runs through the socket's contacts on its way to the
display, so the socket adds no branch to the bus.

- Pin 16, the 12 V supply of the standard, is empty. The interface takes its
  power from USB, and a reader left in the socket cannot drain the battery.
- EV-CAN is not on the socket. A service tool can send only the diagnostic
  requests of the inverter and the update of the VCM supervisor there. The VCM
  forwards them in its [[main-firmware#service-mode|service mode]], with the
  contactors open. The tool cannot send a torque request, or anything to the
  OBC/DC-DC.
- The socket is not for generic scan tools. Aphid-CAN has none of the OBD-2
  protocols, and a scan tool sends on `0x7df` and `0x7e0` to `0x7e7`, which
  the [[bootloader#frames|bootloader]] uses. It could disturb a firmware
  update, and its traffic wakes the ECUs. A label on the socket says "Aphid-CAN
  service only".

![Pinout of the OBD-2 service socket](/static/generated/wiring/obd_2_socket_pinout.svg#inline "OBD-2 service socket")

# Messages {#messages}

Aphid-CAN runs classic CAN at 500 kbit/s with standard 11-bit identifiers. The
messages are defined in
[`crates/aphid-can`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/aphid-can), and the tables on this page are
made from that code. [[#layouts]] has the content of each message.
An identifier is a base plus the node ID of the sender in the low four bits. Only the live data of the
VCM, from `0x630`, uses those bits for the message:

![[generated/aphid-can-messages.md]]

[[contactors#aphid-can]] says how the contactor command and the BMS messages
are used, [[display#can]] describes the vehicle and the trip status, and
[[main-firmware#fault-reports]] the fault status. [[main-firmware#live-data]] is about the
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
| 15 | Service tool, see [[can-usb]] |

Every message is eight bytes. Byte 6 has an alive counter that runs from 0
to 15, and byte 7 a CRC-8/AUTOSAR over the identifier and the bytes before
it. All the messages together take about 19 % of the bus, of which the live data of the
VCM is 1.6 %. This is calculated and not measured.

## Changes to a message {#changes}

An identifier keeps its meaning for good. A message with an incompatible layout, scale or unit gets a
new identifier, and the old one is never used again. A unit with another version then misses the
message, and does not read a wrong value from it. Reserved bits are sent as 0 and ignored, so a later
version can use them in the same message.

The VCM, its supervisor, the BMS, the display and the [[manager]] share one major version. An
incompatible change raises it in all of them. Below 1.0.0 the minor version does that.

# Sleep and wake {#sleep}

The [[bms|BMS]] controllers and the [[display]] have an always-on 12 V
supply. They sleep while the car is off, and traffic on Aphid-CAN wakes them.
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

The VCM does not wake on Aphid-CAN. The key or a charge cable wakes it; see
[[vcm#operating-states]].

# Content of each message {#layouts}

- Bytes count from 0, and bit 0 is the lowest bit of a byte. A number of more than one byte has its high byte first.
- In a field of two or more bytes, the bits count in the number that those bytes make together.
- A signed number is in two's complement.
- "Unknown" means that the sender does not know the value.
- Bytes 0 to 5 that are not in a table are reserved. Bytes 6 and 7 are described under [[#messages]].

![[generated/aphid-can-layouts.md]]

# Reasons of a BMS {#reasons}

The BMS status has one code for why the BMS holds its contactors open, and one for why it asks the VCM to open
them. The state says which table the first one is from. The fault status repeats the code that led to the fault.
[[contactors#bms-rules]] says what the BMS does in each case.

A block, while the state is Blocked:

![[generated/bms-block-reasons.md]]

A trip, while the state is Tripped:

![[generated/bms-trip-reasons.md]]

An open request, in every state:

![[generated/bms-open-reasons.md]]
