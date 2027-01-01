---
title: Driver display
category: Electronics
tags: [display, electronics, canbus]
created: 2026-12-21
---

The driver display is a round screen that will replace the speedometer of
the 1961 Beetle. It keeps the look of the original VDO dial. It gets what it
shows from the [[vcm|VCM]] over [[Aphid-CAN]], except the
[turn signal lamp](#turn-signal), which has an input of its own.

The display and the MCU are chosen. The board is not designed. The firmware in
[`ecus/display/firmware`](https://github.com/aphid-ev/aphid-ev/tree/main/ecus/display/firmware)
is written for ST's development kit STM32U5G9J-DK1. It shows a test pattern on
the kit's own screen for five seconds, and then the dial with simulated Aphid-CAN
messages. It has not run on the kit yet.

# What it shows {#views}

| Car | Shown |
| --- | --- |
| Awake, not ready | Speed, state of charge, direction, odometer |
| Ready or driving | The same, and a green READY |
| Charging | State of charge and charging power |
| No message from the VCM for 500 ms | The last odometer reading and the turn signal lamp only. Every other value is blank and no gear is lit |
| Not kept awake for 1 s | Nothing, the backlight is off |
| Not kept awake for 5 s | Asleep |

[[Aphid-CAN#sleep]] says what keeps the display awake.

READY tells the driver that the car can be put into gear. It comes on when
the driver has turned the key to START, the contactors are closed and no
fault is latched, and it stays lit while driving. See
[[vcm#operating-states]].

A value that is no longer received is blanked and never left standing,
because an old speed or an old direction looks the same as a current one.

The turn signal lamp is a green double arrow, the same for left and right. It
is shown whenever the backlight is on, also while the car charges.

The first version has no warning lamps and no high beam indicator. The layout
of the dial is not decided.

# Graphics {#graphics}

The dial, the two needles and the turn signal lamp are SVG files in
[`crates/display-ui/assets`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/display-ui/assets).
They are rasterized to 16-bit bitmaps when the firmware is built, so the MCU
does not need to know about SVG. The files there now are placeholders until
the real dial is drawn.

| Bitmap | At 480 × 480 | At 720 × 720 |
| --- | --- | --- |
| Dial | 461 KB | 1037 KB |
| Placeholder needle, with transparency | 24 KB | 51 KB |
| Placeholder battery needle, with transparency | 6 KB | 12 KB |
| Turn signal lamp | 3 KB | 6 KB |
| Characters, in three fonts | 18 KB | 38 KB |

The smaller size is for the development kit's own screen. A firmware contains
only the size it uses. The README beside the files says how to draw them.

The characters are bitmaps too, made from the font Barlow Condensed in the same
step. There are three fonts, each with only the characters it needs:

| Font | Characters | Size at 720 × 720 |
| --- | --- | --- |
| Odometer | 0–9 | 54 pixels |
| Gear, bold | R, N and D | 80 pixels |
| Text for short messages | A–Z, a–z, 0–9 and space | 40 pixels |

The odometer shows five digits and goes on from 0 after 99,999 km, like the
original. The reading in the VCM does not. The letters D, N and R are always there,
and the selected gear is lit while the other two are muted. Another SVG file,
which is never shown, says where the odometer and the gear are written and in
which colour. The firmware does not show any messages yet.

The state of charge is shown like the fuel in an old car, by a small needle that
points down at a scale from 0 to 1/1. The needle is removed while the state of
charge is unknown, so that it cannot be taken for an empty battery.

The bitmap of the turn signal lamp has the dial behind the symbol, so the MCU
copies it to light the lamp and copies the dial to turn it off. The lamp is at
the top between 60 and 80. The needle covers the middle of it at 70 km/h, and
the arrows can still be seen on both sides.

Each needle is one bitmap that the MCU rotates to its value for every frame.
Two frames take turns, one shown while the other is drawn. Each remembers
the values that it shows. When one of them changes, the old needles are
removed, the odometer, the gear and the lamp are drawn again, and the new
needles are drawn over them. The rest of the dial is not touched.

# Speed and distance {#speed}

The original speedometer is driven by a cable from the front wheel. The
display uses the motor speed instead. The gearbox is locked in second gear
and there is no clutch, so the motor speed and the car's speed have a
constant ratio. The VCM has the gear ratio, the final drive ratio and the tyre
circumference as [[main-firmware#car-speed|parameters]], and sends the speed
ready to show.

The VCM also counts the distance and keeps the odometer, see
[[main-firmware#odometer]]. The display shows the last reading it got from the
VCM and stores nothing. When the VCM is lost while the display is awake, the last
reading stays. The odometer is not shown when:

- no reading has arrived since the display woke
- the VCM does not know the reading

# Turn signal {#turn-signal}

The turn signals stay on the Beetle's original harness, so no ECU knows their
state. The original speedometer has one green lamp for both sides, fed by one
lead that goes on and off with the signals. The display takes over that lead on
an input of its own.

The symbol follows the lead and does not flash by itself. If the flasher relay
changes its rate because of a broken bulb, the driver sees it on the display.

The lead does not keep the display awake, so a lead that is stuck at 12 V does
not drain the battery through the screen. The VCM keeps the display awake while
the key is on. If Aphid-CAN is cut while driving, the display goes dark after 1 s,
and the symbol with it.

The input will have the circuit of the
[[vcm-electrical#switch-inputs|switch inputs of the VCM]]: a 4.7 kΩ pull-down,
a divider of 220 kΩ over 150 kΩ, a BAV99 clamp and 10 nF at the pin of the
MCU. The pull-down goes straight to ground, without the FET that some of the
VCM's inputs have. That assumes that the lead is dead with the key off.

The circuit also assumes that the lead has 12 V while the lamp is lit, and that
the lamp got its ground from the housing of the speedometer. Neither has been
measured in the car.

# Panel {#panel}

The panel is a [Waveshare 4-DSI-TOUCH-C](https://www.waveshare.com/wiki/4-DSI-TOUCH-C),
made for the Raspberry Pi. None of these figures has been measured yet.

| Property | Value | Source |
| --- | --- | --- |
| Resolution | 720 × 720, round | Waveshare |
| Visible diameter | 102 mm | Waveshare drawing |
| Outer diameter | 126 mm | Waveshare drawing |
| Depth | 8.5 mm, and studs of up to 4.8 mm | Waveshare drawing |
| Board mounting | Four M2.5 studs, see [below](#mounting) | Waveshare drawing |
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

# Mounting {#mounting}

The display board will be mounted on the back of the panel, on its four M2.5
studs. The adapter that connects the panel to the development kit is mounted
in the same way.

The positions are in millimetres from the centre of the panel, seen from
behind, with x to the right and y up. They come from Waveshare's
[drawing](https://files.waveshare.com/wiki/4-DSI-TOUCH-C/4-dsi-touch-c-20250726.pdf)
and [3D model](https://files.waveshare.com/wiki/4-DSI-TOUCH-C/4-DSI-TOUCH-C_3d.zip),
which agree. They have not been measured on a panel.

| Feature | Position | Size |
| --- | --- | --- |
| M2.5 studs | (-23, 21.5), (35, 21.5), (-23, -27.5), (35, -27.5) | 5 mm across, 2.9 mm high |
| M4 studs | (±37.5, ±37.5) | 7.1 mm across, 4.8 mm high |
| Recess with the connectors | x from 22 to 44, y from -23.5 to 12.5 | 22 mm by 36 mm |
| DSI connector, in the recess | About (25, -2) | |
| 5 V connector, in the recess | About (25, -18) | |

The M2.5 pattern is 58 mm by 49 mm and is not centred on the panel. Seen from
the front, the x values change sign.

The M4 studs are 1.9 mm higher than the M2.5 studs, so a board that reaches
them needs spacers. The adapter is planned with about 10 mm, which also leaves
space for the folded DSI cable. That height is an estimate, and the adapter
will show whether it is right.

The panel is 126 mm across for the first 6.5 mm behind the front, and 120 mm
for the last 2 mm. The drawing gives neither the depth of the threads nor
which edge is the top of the picture. Both have to be checked on the panel.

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

The display has an always-on 12 V supply from the Beetle's original fuse
box, through a fuse of its own in the dash. It grounds to the body there.
Which terminal of the fuse box is always live has to be checked in the car,
and the fuse is sized when the board's current is known.

The display sleeps while the car is off. Traffic on Aphid-CAN wakes it, in the
same way as the [[bms|BMS]] controllers; see [[Aphid-CAN#sleep]]. It also wakes
for the [[can-usb|CAN/USB interface]], so its firmware can be
changed with the key off. A watchdog resets a display that hangs, because it
would otherwise stay on and drain the 12 V battery.

![Schematic of the driver display with Aphid-CAN from the front battery pack through the service socket, its ground to the body and notes about the 12 V supply and the turn signal lead](/static/generated/wiring/driver_display.svg#inline "Driver display")

The loom drawings are on [[Cab loom#display-branch]].

Three other supplies were rejected:

- **An output of the VCM:** the lead has to go through the tunnel, and only
  the VCM can switch the display on.
- **The feed of the front BMS:** a short in the dash would blow the fuse of
  the BMS, which could open the contactors while driving.
- **The EV relay:** its fuse also feeds the inverter ignition, the OBC/DC-DC
  and brake switch 2, and the display would go dark if the VCM opened the
  relay because of a fault.

# Aphid-CAN {#can}

The VCM sends two messages to the display. Their layout is in
[`crates/aphid-can`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/aphid-can).

| Message | Identifier | Period | Content |
| --- | --- | --- | --- |
| Vehicle status | `0x600` | 50 ms | Speed, state of charge, state, direction |
| Trip status | `0x610` | 200 ms | Battery power, odometer in metres |

Aphid-CAN also carries the [[contactors#aphid-can|contactor commands]], and a BMS that
gets none for 100 ms opens its contactors. The display therefore sends only
its bootloader's frames and the answers to parameter requests, and its
transceiver has to release the bus by itself when the MCU holds the transmit
pin active.

Aphid-CAN reaches the display from the front battery pack, through the
[[Aphid-CAN#service-socket|service socket]] under the dash. The display is the end
of the bus and has a 120 Ω termination; the other one is in the VCM. With
the display unplugged the bus has one termination left.
