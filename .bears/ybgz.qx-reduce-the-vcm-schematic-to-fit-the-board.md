---
id: ybgz.qx
title: Reduce the VCM schematic to fit the board
status: open
priority: P1
created: "2026-12-29T20:22:40.708990800Z"
updated: "2026-12-29T20:22:40.708990800Z"
tags:
  - manual
  - vcm
  - hw
  - safety
---

## Summary
Change the schematic to the smaller VCM that the user decided on 2026-12-29. It removes about 630 mm² of the 2,460 mm² of courtyard on the top side. `ybgz.ch` adds 40 mm² for the pedal home switch. The `vcm-electrical` wiki page and the wiring model already describe the result.

Reference designators are those of commit c7c8fe1. Do not renumber before the deletions are done.

## Delete
| Function | Parts |
| --- | --- |
| Low-side sheet, whole | U1101 to U1104, R1101 to R1126, C1101 to C1110, D1101, D1102 |
| Read-backs of IO 3 and IO 4 | R1035 to R1040, C1013, C1015, D1001, D1002 |
| Current reading and fault output of the lock bridge | R1202, C1202, R1206 |

The lock bridge U1201 and the LOCK FB and CHG STOP inputs stay. R1204 stays on the current output, because it sets the current limit. The fault pin is left open.

## Change
1. **Relays.** U1001 OUT2, which was IO 3, becomes `EV_CTRL` on plug B pin 5. OUT3, which was IO 4, becomes `FAN_CTRL` on plug B pin 15. Keep their input resistors and header capacitors: R1005, R1007, R1011, R1012, C1003 and C1005.
2. **Header.** Pins A10, B6 and B16 are unconnected.
3. **Main MCU.** Replace U301 with the STM32G491RET6, symbol `STM32G491RETx`, the part on the BMS master. Pins are below. It has one 100 nF capacitor for each VDD pin.
4. **Pull-down FETs.** Replace Q701 to Q708 with four dual 2N7002DW in SOT-363. All eight inputs keep their FET. Put BRAKE 1 and BRAKE 2 in different packages.
5. **Pull-downs.** Change the ten 4.7 kΩ resistors on the inputs, R715 to R718, R720, R722, R732 to R734 and R736, to 0603.
6. **Debug connectors.** Replace J301 and J601 with the symbol `Connector:Conn_ST_STDC14` and the footprint `Connector_PinHeader_1.27mm:PinHeader_2x07_P1.27mm_Vertical_SMD`, on the underside. Exclude them from the JLCPCB assembly. Leave pins 1, 2, 9, 10, 13 and 14 open. Pin 11 goes to ground.

## Pins of the main MCU
A suggestion, checked against the I/O structures in table 12 of the STM32G491 datasheet. The schematic is the reference when it differs. The switch inputs can swap among each other, and so can the plain outputs. The accelerator inputs keep their pins, on two ADCs.

| Signal | Pin | Signal | Pin |
| --- | --- | --- | --- |
| ACCEL1_AIN | PC0, 8 | BRAKE_LIGHT_CMD | PC1, 9 |
| ACCEL2_AIN | PC2, 10 | REVERSE_LIGHT_CMD | PA0, 12 |
| ACCEL_5V_AIN | PC3, 11 | EV_CTRL_CMD | PA1, 13 |
| ACCEL_HOME_DIN | PA11, 45 | FAN_CTRL_CMD | PA2, 14 |
| HS1_ISENSE | PA4, 18 | HS1_FAULT_NRST | PA3, 17 |
| SAFE_PWR_AIN | PA6, 20 | HS1_SENSE_EN | PA5, 19 |
| VIN_AIN | PA7, 21 | HS1_SEL0 | PC5, 23 |
| PP_AIN | PB15, 37 | HS1_SEL1 | PB0, 24 |
| IGN_DIN | PC6, 38 | CHG_LED_GREEN_CMD, TIM3_CH4 | PB1, 25 |
| CRANK_DIN | PC7, 39 | CHG_LED_RED_CMD | PB2, 26 |
| D1_DIN | PC8, 40 | DCDC_EN_CMD | PB10, 30 |
| D2_DIN | PC9, 41 | POWER_HOLD | PA8, 42 |
| R1_DIN | PA12, 46 | MAIN_LED | PB4, 57 |
| R2_DIN | PB5, 58 | LINK, TX and RX | PA9, 43 and PA10, 44 |
| INTLK_DIN | PB7, 60 | CAN1, RX and TX | PB8, 61 and PB9, 62 |
| BRAKE1_DIN | PC13, 2 | CAN2, RX and TX | PB12, 34 and PB13, 35 |
| PARK_BRAKE_DIN | PC14, 3 | FRAM SCK, MISO, MOSI | PC10, 52, PC11, 53 and PC12, 54 |
| BRAKE2_DIN | PC15, 4 | FRAM_CS | PD2, 55 |
| LOCK_FB_DIN | PC4, 22 | LOCK_NSLEEP | PB6, 59 |
| LOCK_A_CMD | PB11, 33 | LOCK_B_CMD | PB14, 36 |
| CHG_STOP_DIN | PA15, 51 | | |

The crystal is on PF0 and PF1, reset on PG10 and SWD on PA13, PA14 and PB3. No pin is spare. Do not use PB4 or PB6 for an input with a clamp, because they tolerate only 5.5 V. PB6 is high-impedance in reset, and the pull-down inside the DRV8876 then keeps the bridge asleep. PB4 has a pull-up in reset, so the LED may glow faintly then. PB4 and PB6 have dead-battery pull-downs for USB Type-C, which the firmware has to disable, as embassy does by default.

## Safety
- SAFE PWR, its divider to both MCUs, the interlock and the monitor's CAN transceiver do not change.
- A shorted EV CTRL or FAN CTRL wire now leaves the relay off.

## Expected result
ERC is clean, the header has the pinout of the wiring model, and the schematic matches the `vcm-electrical` page. Remove the paragraph at the top of that page about what the schematic does not have.
