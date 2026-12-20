---
id: ybgz.9k
title: Redesign the VCM schematic around the STM32G491 and STM32G431
status: done
priority: P1
created: "2026-11-22T11:07:08.864077277Z"
updated: "2026-12-20T11:23:51.783114654Z"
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
- Put the main MCU's IO 1 to IO 4 switch inputs on the four channels of one timer and their read-backs on four capture channels of a second timer, with ADC on the read-backs. IO 1 and IO 2 are low-side switches. IO 3 and IO 4 are channels of high-side chip 1. Put LED GRN on a timer channel.
- Give the monitor its own regulator, crystal, debug connector and CAN1 transceiver. Its pull-down keeps SAFE PWR off in reset, and it drives the standby pin of the main MCU's CAN1 transceiver and the main MCU's reset.
- Draw the PP circuit so that it sends a wake pulse to the power sheet's `PP_WAKE` input when a cable is plugged in, and no level while the cable stays in. The `vcm-electrical` page has the reason.
- Update the notes on the `vcm` and `vcm-electrical` wiki pages that say the schematic still has the old design.

## Sheets
The I/O is split by function, not into analog and digital.

| Sheet | File | State on 2026-12-15 |
| --- | --- | --- |
| Power | `power.kicad_sch` | Drawn |
| CAN | `can.kicad_sch` | Drawn |
| Accelerator | `accelerator.kicad_sch` | Drawn |
| High-side outputs | `h-s_out.kicad_sch` | Drawn |
| Low-side outputs | `l-s_out.kicad_sch` | Drawn |
| Inputs | `inputs.kicad_sch` | Drawn on 2026-12-15 and checked against the netlist |
| Charge inlet | `charge_inlet.kicad_sch` | Drawn by the user and checked against the netlist by Claude on 2026-12-19 |
| MCU, Monitor, Connectors | `mcu.kicad_sch`, `monitor.kicad_sch`, `connectors.kicad_sch` | Drawn by the user to the pin allocation Claude proposed on 2026-12-19, and checked against the netlist. The root sheet is wired and ERC passes with two footprint warnings for the header |
| analog, digital, reset | `analog.kicad_sch`, `digital.kicad_sch`, `reset.kicad_sch` | Earlier design, no longer on the root sheet. Delete the files |

The reset sheet's crank logic is not carried over. As drawn it holds the main MCU in reset except while cranking. The `vcm-electrical` page has an open-drain output of the monitor on the main MCU's `NRST`, with 100 nF, on the MCU sheet. Claude recommended this on 2026-12-13. The reset sheet is off the root sheet since then.

## To fix on the drawn sheets
- Charge inlet, R139 between the 220 nF capacitor and the gate of the BSS84: change 1 MΩ to 330 kΩ. Claude suggested it on 2026-12-19 and the user agreed the same day. With 1 MΩ the wake pulse is too short below a 10 V battery. The `vcm-electrical` page has the timing with 330 kΩ. The wiki already says 330 kΩ.
- Claude reviewed the whole netlist twice on 2026-12-19. Every finding is fixed.
- PB8 is BOOT0 on both MCUs and has CAN RX, which idles high. The option bytes have to take the boot selection off the pin when a board is first programmed.
- Claude checked the reset state of PB4 and PB6 and the 5 V tolerance of every used pin against DS13122 (G491) and the G431 datasheet on 2026-12-20.
  - PB4 and PB6 get a 5.1 kΩ pull-down only while PA10 or PA9 is high, until the firmware sets `UCPD1_DBDIS` in `PWR_CR3`. Both pins are unconnected on both MCUs, so this has no effect.
  - A switch input sits about a diode drop above its 3.3 V rail whenever the input is high, so it needs an `FT` pin. `BRAKE2_DIN` was on PD9, a `TT_a` pin limited to VDD + 0.3 V. The user moved it to PD10, an `FT_a` pin. The other switch inputs were already on `FT` pins.
  - The firmware has to leave the internal pull-ups and pull-downs off on the switch inputs. The datasheet requires that on a pin held above VDD + 0.3 V.
  - Not checked: `HS1_ISENSE` and `HS2_ISENSE` are on `TT_a` pins without a clamp diode. If a VNQ7050AJ fails with its sense pin at 12 V, about 0.16 mA flows into the pin.
- Every component has a footprint, and every part to assemble has its JLCPCB number in the `JLCPCB` field. Claude looked up two of the numbers on 2026-12-20 and did not check the others.
- C1014 and C1016, the 100 nF on the VCC pins of the high-side chips, are C14663, 50 V in 0603. The crystals' load capacitors are 10 pF, C32949, for a crystal with a load capacitance of 9 pF. Claude looked both numbers up on 2026-12-20.
- Test points: the five rails and EN, `POWER_HOLD`, `PP_WAKE` and the serial link between the MCUs. The user left the others Claude listed for the layout, if the board has room. Ground is on the header pins.
- L401 is the CENKER CKCS6045, C354635, on `aphid:L_CENKER_CKCS6045`. Claude drew that footprint on 2026-12-20 from the land pattern in CENKER's datasheet: two pads of 1.8 mm by 5.7 mm, 2.4 mm apart. The pads of `L_Taiyo-Yuden_NR-60xx` sit 0.35 mm further out on each side. The part is 4.7 mm tall at most, which is not checked against the enclosure.

## Accelerator sheet
Agreed on 2026-12-13 and drawn. The `vcm-electrical` page has the circuit: 10 nF at the ACCEL 1 and ACCEL 2 header pins, then per MCU and per signal a divider of 22 kΩ over 33 kΩ at 1 %, 100 nF at the ADC pin and a clamp to that MCU's own 3.3 V rail. The clamp was a BAT54S and is a BAV99W since 2026-12-20, because the leakage of a hot Schottky diode shifts all four readings the same way. ACCEL 5V has the same divider, filter and clamp per MCU and no 10 nF.

Labels as drawn: `ACCEL1`, `ACCEL2`, `ACCEL_5V` in, and `ACCEL1_AIN`, `ACCEL2_AIN`, `ACCEL_5V_AIN`, `ACCEL1_MON_AIN`, `ACCEL2_MON_AIN`, `ACCEL_5V_MON_AIN` out.

Put the six sense nets on ADC pins with the `FT_a` structure where the package has them. Such a pin tolerates a voltage above its supply, which a `TT_a` pin does not. The STM32G431 in LQFP48 has three: PB11 (ADC12_IN14), PB12 (ADC1_IN11) and PB15 (ADC2_IN15). The STM32G491 in LQFP100 has PC0, PC2, PC3, PB15, PD8, PD10 to PD13 and PE8 to PE13. `CAN1_STB` on the monitor needs a 5 V tolerant pin as well, of any `FT` kind.

## High-side sheet
Drawn on 2026-12-14 to the allocation after the spare I/O change, which Claude proposed and the wiki documents.

| Chip | OUT0 | OUT1 | OUT2 | OUT3 |
| --- | --- | --- | --- | --- |
| U8, main MCU | `BRAKE` | `REVERSE` | `IO3` | `IO4` |
| U9, monitor MCU | `SAFE_PWR` | `DCDC_EN` | `CHG_LED_RED` | `CHG_LED_GREEN` |

As drawn: `+12V` and 100 nF on VCC, GND straight to ground, 15 kΩ in series with every logic pin, 100 kΩ pull-downs on the MCU side of the inputs, 10 nF 100 V on the outputs, and the two SAFE PWR dividers of 100 kΩ over 10 kΩ with 100 nF. Each current sense network is 560 Ω from CS to a midpoint, 560 Ω from the midpoint to ground, and 15 kΩ with 10 nF from the midpoint to `HS1_ISENSE` or `HS2_ISENSE`.

`IO3` and `IO4` each have a read-back, `IO3_AIN` and `IO4_AIN`: 27 kΩ over 10 kΩ, 100 nF and a BAT54S to `+3V3_MAIN`. R67 and R68 are the unpopulated pull-ups from `+12V` to the header pin, 4.7 kΩ in 0805. The `vcm-electrical` page has the reason for the value and what a fitted pull-up costs.

The monitor drives SEL1 of U9 through R60 from `HS2_SEL1`. The user decided this on 2026-12-15, against an earlier note that tied SEL1 low. The monitor has pins to spare, and it can then measure the current of an LED output that gets another use.

## Low-side sheet
Drawn on 2026-12-14. Four VNL5090S5-E: `EV_CTRL`, `FAN_CTRL`, `IO1` and `IO2`. All signals go to the main MCU. Per switch:
- VCC from the 5 V rail through 1 kΩ, with 100 nF at the pin.
- INPUT through 1 kΩ from `<name>_CMD`, with a 100 kΩ pull-down at the pin.
- STATUS with a 10 kΩ pull-up to `+3V3_MAIN` and 1 kΩ in series to `<name>_NFAULT`.
- SOURCE to ground. DRAIN to the header with 10 nF, 100 V. No flyback diode.

`IO1` and `IO2` have the read-back of the high-side spares, `IO1_AIN` and `IO2_AIN`. R85 and R93 are the unpopulated pull-ups.

## Inputs sheet
Claude proposed the circuit on 2026-12-15 and the user agreed to it the same day. The `vcm-electrical` page has it under the 12 V switch inputs, with the reasons.

For each of the ten inputs:
- 10 nF, 100 V at the header pin.
- A 4.7 kΩ pull-down in 0805.
- On every input except IGN and CRANK the pull-down returns to ground through a FET of the 2N7002 class with its gate on `+5V`. Each of the eight has its own FET. Only D2, R2, PARK BRK and INTLK need it for the sleep current. The user asked for the other four on 2026-12-15, so that an input can change between a normally open and a normally closed switch.
- For each MCU that reads the input: 220 kΩ over 150 kΩ, 10 nF at the pin and a BAV99 to ground and that MCU's own 3.3 V rail. The pin has to be 5 V tolerant.

Labels as drawn: the header side is `IGN`, `CRANK`, `D1`, `D2`, `R1`, `R2`, `PARK_BRAKE`, `BRAKE1`, `BRAKE2` and `INTLK`. Each has a `<name>_DIN` output, and `BRAKE1`, `BRAKE2` and `INTLK` also have `<name>_MON_DIN`.

Seven inputs go to the main MCU only. BRAKE 1, BRAKE 2 and INTLK go to both, so the sheet has 13 dividers and 13 BAV99. `IGN` also goes to the power sheet.

The sleep requirement on the `vcm-requirements` page went from 0.1 mA to 0.5 mA on 2026-12-15, because the dividers on the four live inputs draw 0.26 mA while the car sleeps.

## Done
- The power sheet, drawn on 2026-12-12: the SQD50P06-15L in the B+ feed, an SMBJ20A that clamps at 32.4 V, the LMR51610, both TLV75533, the TPS7B4255-Q1 and the enable network.
- The `ModICE_ME-MX_40` symbol in the `aphid` library, with pins A1 to A20 and B1 to B20. Its footprint, `aphid:ModICE_ME-MX_40`, has the board outline of the enclosure and keep-out areas. Claude checked it on 2026-12-20 against the PCB drawing the user supplied. Not checked: which pin group is plug A, and whether the centre keep-out belongs on the back layer too. The symbol in the `aphid` library still names the footprint library `aphid-vehicle-controller`, and so does the 24-position symbol, whose footprint is deleted.
- The CAN sheet, drawn on 2026-12-13. The `aphid:ACT1210D` footprint was corrected to TDK's land pattern on the same day.

## Parts
JLCPCB numbers:

| Part | Count | JLCPCB |
| --- | --- | --- |
| STM32G491VET6 | 1 | C3209873 |
| STM32G431CBT6 | 1 | C529355 |
| TJA1042T/3 | 3 | C132227 |
| NUP2105L | 3 | C14486 |
| ACT1210D-101-2P-TL00 | 2 | not recorded |
| TLV75533PDBV | 2 | C404027 |
| LMR51610XDBVR | 1 | C20539658 |
| TPS7B4255QDBVRQ1 | 1 | not recorded |
| SQD50P06-15L | 1 | C3281500, stock not checked |
| SMBJ20A | 1 | not recorded |
| VNQ7050AJTR | 2 | C454179 |
| VNL5090S5TR-E | 4 | C2969812 |
| DRV8876PWPR | 1 | C575551 (the Q1 grade is C2860987) |
| BAT54SW, SOT-323 | 5 | C77325 |
| BAV99W, SOT-323 | 21 | C26216 |
| 2N7002 or a like N-channel FET | 9 | not recorded |
| BSS84 | 1 | not recorded |
| 1N4148W | 6 | not recorded |

The buck converter and the H-bridge may be either grade, whichever is in stock at the order. Check stock of every part before starting the layout, since a substitute can change a footprint. The TPS7B4255QDBVRQ1 replaced the TPS7B4250QDBVRQ1 on 2026-12-12. The older part, C188757, is pin-compatible and had 76 in stock on 2026-12-11.

## Not verified
- The pin counts are estimates: about 60 I/O on the main MCU and 25 on the monitor.
- The SMBJ20A figures come from distributor listings, not from a manufacturer's datasheet.
- **Safety.** The energy of the contactor coils when SAFE PWR switches off. The VNQ7050AJ clamps the pin at about 46 V below the supply and is rated for 30 mJ in a single pulse. No coil inductance or current is on the wiki. Measure or look up the coils before the layout. D1003, an SMBJ20A, and D1004, a 1N4007, are unpopulated footprints for a clamp across the output, added on 2026-12-20. Fit them if a measurement on a contactor shows a large negative pulse. With the supply at 16 V and the chip's clamp at its minimum, the SMBJ20A and the chip may share the energy. Claude recalled that minimum as 41 V and did not check it. An SMBJ15A in the same footprint clamps earlier. Decided on 2026-12-20: D1003 and D1004 are removed from the VCM. The user pulled the 13 V supply off a held main contactor and the coil terminals went no lower than about -0.2 V. The precharge contactor was not measured. The clamp moves to the BMS master, which SAFE PWR passes through.
- Whether the thermal shutdown of the VNQ7050AJ acts on one channel or on the chip. The wiki assumes a fault on chip 2 can switch SAFE PWR off.
- The limit of 4 A on IO 3 and IO 4 together uses ST's 23.5 °C/W for a four-layer JEDEC board, not this board.
- The accelerator sensor's output under the VCM's load. `ybgz.eh` checks it on revision A.
- The leakage of the clamps when hot has no guaranteed maximum. Claude read JSCJ's datasheets for the BAV99W, C26216, and the BAT54SW, C77325, on 2026-12-20. The typical curves at 100 °C give about 0.2 µA for the BAV99W and about 11 µA for the BAT54SW. The BAV99W moves a switch input by about 15 mV. The five BAT54SW left are on the IO 1 to IO 4 read-backs and on PP, where the error does not matter.
- The voltage of the unpowered 3.3 V rails while the car sleeps. The clamps of the live switch inputs feed about 0.21 mA into the main MCU's rail and 52 µA into the monitor's. Measure both rails on revision A. If a rail rises toward the MCU's power-on threshold, a bleed resistor on that rail fixes it.

## Expected result
`just vcm erc` passes, and the parts and pins can be read off the schematic for the firmware.