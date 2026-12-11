---
id: ybgz.9k
title: Redesign the VCM schematic around the STM32G491 and STM32G431
status: open
priority: P1
created: "2026-11-22T11:07:08.864077277Z"
updated: "2026-12-11T20:35:37.197423169Z"
tags:
  - manual
  - vcm
  - hw
  - safety
depends_on:
  - 6duk.th
---

## Steps
- Draw the schematic in `ecus/vcm/hardware` to the `vcm-electrical` wiki page, which has the circuit behind every pin, the parts, the channel allocation of the switches and the timer pins. The old design does not carry over: the STM32F405RG, STM32F091CC, BTS6143D, VND7NV04, TPS5430 and AMS1117 all go.
- Replace the ModICE ME-MX 24 header with the 40-position header, 581-01-40-011, and wire it to the pinout under I/O on the `vcm` wiki page. The page's drawing on `pinouts` shows what lands on each pin.
- Remove the lower contactor, upper contactor and precharge low-side outputs. The BMS controllers switch the coils now.
- Put the main MCU's IO 1 to IO 4 switch inputs on the four channels of one timer and their read-backs on four capture channels of a second timer, with ADC on the read-backs. Put LED GRN on a timer channel.
- Give the monitor its own regulator, crystal, debug connector and CAN1 transceiver. Its pull-down keeps SAFE PWR off in reset, and it drives the standby pin of the main MCU's CAN1 transceiver and the main MCU's reset.
- Size the P-channel FET for the 10 A feed and choose a TVS that clamps below 40 V, the limit of the VNQ7050AJ and DRV8876.
- Update the notes on the `vcm` and `vcm-electrical` wiki pages that say the schematic still has the old design.

## Parts
JLCPCB numbers:

| Part | Count | JLCPCB |
| --- | --- | --- |
| STM32G491VET6 | 1 | C3209873 |
| STM32G431CBT6 | 1 | C529355 |
| TJA1042T/3 | 3 | C132227 |
| NUP2105L | 2 | C14486 |
| TLV75533PDBV | 2 | C404027 |
| LMR51610XDBVR | 1 | C20539658 |
| TPS7B4250QDBVRQ1 | 1 | C188757 |
| VNQ7050AJTR | 2 | C454179 |
| VNL5090S5TR-E | 6 | C2969812 |
| DRV8876PWPR | 1 | C575551 (the Q1 grade is C2860987) |

The buck converter and the H-bridge may be either grade, whichever is in stock at the order. Check stock of every part before starting the layout, since a substitute can change a footprint. The TPS7B4250QDBVRQ1 had 76 in stock on 2026-12-11, the lowest of the set; Infineon's TLE4250-2G is the equivalent if it runs out.

## Not verified
- The pin counts are estimates: about 60 I/O on the main MCU and 25 on the monitor.

## Expected result
`just vcm erc` passes, and the parts and pins can be read off the schematic for the firmware.