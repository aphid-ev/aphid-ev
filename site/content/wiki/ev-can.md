---
title: Nissan Leaf EV-CAN
category: Software
tags: [canbus, leaf, pdm, electrical, software]
created: 2024-05-19
---

The EV-CAN network is the main CAN bus used by the donor Nissan Leaf
components. In the Aphid it is the OEM powertrain bus, which the
[[vcm|DIY VCM]] uses to talk to the [[inverter|traction inverter]] and the
[[obc|Mitsubishi OBC/DC-DC]]. The DIY ECUs use a second bus, [[Aphid-CAN]].

The supervisor of the VCM also listens to EV-CAN and checks the torque requests that the main MCU sends.

# Electrical

As any CAN bus, the EV-CAN network uses a twisted pair for differential
signalling to improve noise immunity.

## Signalling

In the Leaf, EV-CAN uses ISO 11898-1 with 11-bit identifiers and a 500 kbit/s baud rate.
It has the same baud rate in the Aphid.

## Topology {#topology}

A well-functioning CAN bus should have a linear topology with short stubs
sticking out and a 120 Ω termination at each end. In the Aphid the bus runs VCM
to OBC/DC-DC to inverter and is terminated at the VCM and inverter; the
OBC/DC-DC is an unterminated intermediate node.

[[Aphid-CAN#topology]] has the schematic of both buses.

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
