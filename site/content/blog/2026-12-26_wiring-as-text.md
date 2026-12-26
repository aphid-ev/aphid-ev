---
title: Wiring a Beetle in a text editor
slug: wiring-as-text
author: lhelge
created: 2026-12-26
image: /static/blog/wiring.webp
description: The car's wiring is now described in text files, and the schematics, harness drawings and parts list are generated from them. The tool is called wirebug, of course.
tags: [blog, wiring, electronics, software]
draft: false
---

The original wiring in a 1961 Beetle is wonderfully simple. Ours won't be.
There are two battery packs, an inverter, a charger, a coolant pump and four
control units that all need to be connected to each other, and to what is
left of the original car.

That takes two kinds of drawings. A schematic shows how a system works, and a
harness drawing shows how to build the cable: which pin, which colour, which
size and how long. They describe the same wires, so if you draw them by hand
you have to keep them in agreement by hand.

# Yes, I wrote another tool

I [[Aphid migration|promised]] that the detour was over. Then I went and made
[wirebug](https://github.com/LHelge/wirebug). You describe the components,
connectors and wires in text files, and it generates the drawings.

This is the cable to the ignition key:

```text
cable key_loom "Key loom" {
    type:   "2-core";
    length: 2.0;

    wire violet 0.5 "IGN"   [ic_key.ign,   key.ign];
    wire grey   0.5 "CRANK" [ic_key.crank, key.crank];
}
```

It is two metres long with two 0.5 mm² wires, between an inline connector and
the key switch. This is the harness drawing that comes out:

![Harness drawing of the key loom from the inline connector to the key switch](/static/generated/wiring/key_loom.svg#inline "Key loom")

The same wires also show up in the schematic of the [[vcm#io|VCM inputs]] and
in the list of parts to buy. If I change a colour in the text file, it
changes in all of them.

# Letting the computer complain

The best thing about having the wiring as text is that a program can check
it. When I upgraded wirebug in November, it got a new check for wires that
are missing from the harness drawings. It found 24 of them. Each one was in
the model, but whoever built the harness from the drawings would never have
known about it. That would have been me.

The whole model is currently 101 components and connectors, and 50 drawings.
It covers the electric drivetrain and the circuits that we change. The rest
of the Beetle's wiring stays as it is.

# What we decided along the way

Going through every wire in the car forces a lot of decisions. A few of them:

- **The Beetle keeps its ignition circuits.** The key feeds the original
  circuits like it always has. The [[vcm|VCM]] only listens to it.
- **The looms come apart.** The key, accelerator, brake and gear lever each
  have a branch with its own connector, so one can be unplugged without
  taking out the whole [[Cab loom|loom]].
- **Precharge goes in the front battery.** The current measurement sits there
  too, so the rear [[batteries|pack]] only needs its cells, two contactors and
  a BMS board.

All drawings are on the [[wiring]] page. They will change before we start
crimping. The connectors for the high voltage cables are not chosen yet, for
example.

# Where are we?

The wiring is one part of the project. This is where the rest is at the end of
the year:

- **System design.** Nearly done. The wiring, the CAN messages and the
  [[contactors|contactor sequence]] are decided. The high voltage connectors
  are still to be chosen.
- **[[can-usb|CAN/USB interface]].** The new board is laid out and the
  firmware is written, but the board is not ordered yet.
- **[[bootloader|Bootloader]].** It can receive new firmware over CAN and checks
  it before starting it. So far this is only tested on a computer.
- **[[vcm|VCM]].** The schematic is drawn and I have started on the layout.
  The basic structure of the firmware is in place.
- **[[bms|BMS]].** The schematic for the master board is drawn.
- **[[display|Driver display]].** A new idea: a round screen that replaces
  the speedometer but keeps the look of the original dial. It is mostly a
  plan at this point.

In other words, a lot of drawings and code, and no new hardware on the bench.
The control units deserve a post of their own, but I'll save that until there
are finished boards to show.
