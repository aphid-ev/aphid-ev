---
id: ybgz.9k
title: Redesign the VCM schematic around the STM32G491 and STM32G431
status: open
priority: P1
created: "2026-11-22T11:07:08.864077277Z"
updated: "2026-12-12T00:48:12.749857143Z"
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
- Draw the PP circuit so that it sends a wake pulse to the power sheet's `PP_WAKE` input when a cable is plugged in, and no level while the cable stays in. The `vcm-electrical` page has the reason.
- Update the notes on the `vcm` and `vcm-electrical` wiki pages that say the schematic still has the old design.

## Done
- The power sheet, drawn on 2026-12-12: the SQD50P06-15L in the B+ feed, an SMBJ20A that clamps at 32.4 V, the LMR51610, both TLV75533, the TPS7B4255-Q1 and the enable network.
- The `ModICE_ME-MX_40` symbol in the `aphid` library, with pins A1 to A20 and B1 to B20. Its footprint waits for the layout.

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
| TPS7B4255QDBVRQ1 | 1 | not recorded |
| SQD50P06-15L | 1 | C3281500, stock not checked |
| SMBJ20A | 1 | not recorded |
| VNQ7050AJTR | 2 | C454179 |
| VNL5090S5TR-E | 6 | C2969812 |
| DRV8876PWPR | 1 | C575551 (the Q1 grade is C2860987) |

The buck converter and the H-bridge may be either grade, whichever is in stock at the order. Check stock of every part before starting the layout, since a substitute can change a footprint. The TPS7B4255QDBVRQ1 replaced the TPS7B4250QDBVRQ1 on 2026-12-12. The older part, C188757, is pin-compatible and had 76 in stock on 2026-12-11.

## Not verified
- The pin counts are estimates: about 60 I/O on the main MCU and 25 on the monitor.
- The SMBJ20A figures come from distributor listings, not from a manufacturer's datasheet.

## Expected result
`just vcm erc` passes, and the parts and pins can be read off the schematic for the firmware.