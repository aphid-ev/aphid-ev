---
title: Driver display
category: Electronics
tags: [display, electronics, canbus]
created: 2026-12-21
---

The driver display is a round screen that will replace the speedometer of
the 1961 Beetle. It keeps the look of the original VDO dial and gets
everything it shows from the [[vcm|VCM]] over [[EV-CAN#vehicle-buses|CAN2]].

The display and the MCU are chosen. The board is not designed, and the
firmware in
[`ecus/display/firmware`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/display/firmware) only starts up.

# What it shows {#views}

| Car | Shown |
| --- | --- |
| Awake, not ready | Speed, state of charge, direction, odometer |
| Ready or driving | The same, and a green READY |
| Charging | State of charge and charging power |
| No message from the VCM for 500 ms | The odometer only. Every other value is blank |

READY tells the driver that the car can be put into gear. It comes on when
the driver turns the key to START with the contactors closed and no fault,
and it stays lit while driving. See [[vcm#operating-states]].

A value that is no longer received is blanked and never left standing,
because an old speed or an old direction looks the same as a current one.

The first version has no warning lamps and no turn signal or high beam
indicator. The layout of the dial is not decided.

# Speed and distance {#speed}

The original speedometer is driven by a cable from the front wheel. The
display uses the motor speed instead. The gearbox is locked in second gear
and there is no clutch, so the motor speed and the car's speed have a
constant ratio. The ratio is a calibration parameter of the VCM, which sends
the speed ready to show.

The VCM also sends a counter of the metres driven since it woke. The display
adds the change of that counter to the odometer, so a lost message loses no
distance. The odometer is stored in an FRAM on the display board. FRAM does
not wear out from frequent writes the way flash does, so the reading can be
saved while the car is driving.

The odometer reading is also a calibration parameter of the display. It can
be written over CAN2, for example to carry on from the reading of the old
speedometer.

# Panel {#panel}

The panel is a [Waveshare 4-DSI-TOUCH-C](https://www.waveshare.com/wiki/4-DSI-TOUCH-C),
made for the Raspberry Pi. None of these figures has been measured yet.

| Property | Value | Source |
| --- | --- | --- |
| Resolution | 720 × 720, round | Waveshare |
| Visible diameter | 102 mm | Waveshare drawing |
| Outer diameter | 126 mm | Waveshare drawing |
| Depth | 8.5 mm, and studs of up to 4.8 mm | Waveshare drawing |
| Board mounting | Four M2.5 studs, 58 mm by 49 mm | Waveshare drawing |
| Brightness | 550 cd/m² | Waveshare |
| Supply | 5 V, 0.3 A, on its own connector | Waveshare |
| Operating temperature | 0 °C to 60 °C | Waveshare |
| Controller | JD9365 | Waveshare |
| Interface | MIPI DSI, two lanes, video mode | Linux driver |
| Pixel clock | 36.5 MHz at 60 Hz | Linux driver |

The Linux driver is
[`panel-waveshare-dsi-v2.c`](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/drivers/gpu/drm/panel/panel-waveshare-dsi-v2.c)
in the Raspberry Pi kernel. It has the timings and the commands that start
the panel.

A small controller on the panel switches the backlight and the panel's
supplies and resets. It answers on I2C at address `0x45`. The touch
controller is on the same I2C bus and is not used.

The temperature range is narrow for a car. The Beetle is only driven in
summer.

# MCU {#mcu}

The MCU is an STM32U5G9. Every other DIY ECU uses the
[[vcm#microcontrollers|STM32G4 family]], but no G4 has a DSI interface.

One frame of 720 by 720 pixels in 16-bit colour takes 1 MB. The display
needs two, one to show and one to draw in. The STM32U5G9 has 3 MB of RAM and
4 MB of flash, so the board needs no external memory.

The STM32H747 was the first idea. It has a faster core, but its largest
block of RAM is 512 KB, so it needs an external SDRAM for the frames. A
Linux board was rejected for its start time and the amount of software.

The bootloader does not support the STM32U5 yet. See [[bootloader]] for the
protocol that it has to follow.

# Supply {#supply}

IO 3 of the [[vcm#io|VCM]], a high-side output, feeds the display. The VCM
switches it on while it is awake, so the display also works while the car
charges. The lead follows the tunnel loom to the front battery pack and
joins CAN2 there. The display grounds to the body at the dash.

![Schematic of the driver display with its 12 V from the VCM, CAN2 from the front battery pack and its ground to the body](/static/generated/wiring/driver_display.svg#inline "Driver display")

The loom drawings are on [[Cab loom#display-branch]].

The EV relay was considered. Its circuit has one fuse for the inverter
ignition, the OBC/DC-DC and brake switch 2, so a short in the lead to the
dash would take those out as well. The display would also go dark if the VCM
opened the relay because of a fault.

# CAN2 {#can}

The VCM sends two messages to the display. Their layout is in
[`crates/can2`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/can2).

| Message | Identifier | Period | Content |
| --- | --- | --- | --- |
| Vehicle status | `0x600` | 50 ms | Speed, distance, state of charge, state, direction |
| Energy status | `0x601` | 200 ms | Battery power |

CAN2 also carries the [[contactors#can2|contactor commands]], and a BMS that
gets none for 100 ms opens its contactors. The display therefore sends only
its bootloader's frames and the answers to parameter requests, and its
transceiver has to release the bus by itself when the MCU holds the transmit
pin active.

CAN2 reaches the display from the front battery pack. The display is the end
of the bus and has a 120 Ω termination; the other one is in the VCM. With
the display unplugged the bus has one termination left.
