---
title: Everything in one repository
slug: one-repository
author: lhelge
created: 2026-11-22
image: /static/blog/monorepo.webp
description: The site, the wiring, the boards and the firmware used to live in four repositories that had started to disagree with each other. Now they share one.
tags: [blog, aphid, meta, software]
draft: false
---

After [[test-fit|the test fit]] in September, the work moved back to the
computer. This weekend I moved the whole project into
[a single repository](https://github.com/aphid-ev/aphid-ev).

# Four repositories that disagreed

Until now the project was split in four: this site, the wiring model,
the CAN/USB interface with its bootloader, and the vehicle controller. That
sounds tidy, but the parts depend on each other all the time. A new signal
to the [[vcm|VCM]] changes the wiring, the schematic, the firmware and a wiki
page. That used to be separate changes in three repositories, and it is easy
to forget one of them.

I had forgotten a few. This is some of what turned up during the move:

- The VCM code sent the torque request to the inverter with ID `0x14D`. The
  [[EV-CAN|wiki]] said `0x1D4`, and the wiki was right.
- The wiki had its own mistake on the same page. The example code for
  Nissan's checksum gave the wrong answer.
- The check that compares the two accelerator sensors was inverted, so it
  only accepted readings that were out of range.
- The wiki still described charging with the Leaf [[pdm|PDM]], which
  [[test-fit|doesn't fit in the car]]. The wiring notes had already moved on to
  the charger from the [[obc|Mitsubishi Outlander]].

None of this has been near a motor, so no harm done. I'm still happy to have
found it at the desk and not in the car.

# What's in it

| Directory | Contents |
| --- | --- |
| `site/` | This blog and the wiki |
| `wiring/` | A model of the car's electrical system |
| `ecus/` | Schematics, boards and firmware for each control unit |
| `crates/` | Rust code shared between the control units and the computer |
| `apps/` | Room for a desktop app to configure and update the control units |

The part I like the most is `crates/`. The messages between the control units
are defined there once, and every firmware uses the same definition. If I
change a message, the code that still expects the old one stops compiling or
fails a test.

The site benefits too. The [[wiring|wiring drawings]] on the wiki are
generated from the model every time the site is built, so they always match
what is in the repository.

It also makes life easier for Claude, which does a good part of the typing.
With everything in one place it can follow a signal from the connector to the
firmware and update the documentation in the same change.

# What's next?

There is now a plan with milestones all the way to a driving car. The first
one is to finish the system design: every wire, every CAN message and how the
[[contactors]] open and close. Both the boards and the firmware depend on it.

The first layout of the new [[can-usb|CAN/USB interface]] is also done. It
connects a computer to the CAN bus in the car, so it will be useful for
testing everything else.
