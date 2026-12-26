---
title: The safety concept
slug: safety-concept
author: lhelge
created: 2024-05-31
image: /static/blog/safety.webp
description: How the Aphid is designed to fail safely, with two channels for everything, one safe state and a rule that every single fault must be detected.
tags: [blog, safety]
---

Before any firmware gets written I want to be clear about how the car is
supposed to fail. There are two ways the Aphid can hurt someone:

- The motor produces torque when it shouldn't, so the car accelerates or
  brakes on its own.
- Someone touches a high voltage part that shouldn't be live.

Conveniently, both have the same safe state, which is to **open the battery
contactors**. Without high voltage the inverter can't produce any torque, and
there is nothing outside the batteries to get a shock from.

> [!IMPORTANT]
> No single fault is ever allowed to cause a dangerous situation, and no
> single fault is ever allowed to go undetected.

# Motor torque control

Because of that rule, there are two of everything that matters. Two
accelerator sensors have to agree. Two supply lines to the pedal have to be
within spec. Two microcontrollers in the [[vcm|VCM]] watch each other.

Both the main MCU and the monitor MCU read the accelerator and the brake.
The monitor MCU also listens to the EV-CAN bus and checks that the torque the
main MCU requests matches the pedal. If something doesn't match, the monitor
MCU cuts the high-side feed to the battery contactors and the car coasts to a
halt.

# The interlock loop

On its way from the monitor MCU to the contactors, the high-side feed runs
through an interlock loop. The loop passes through the lid switches on the
[[pdm|PDM]] and [[inverter|the inverter]], and through the emergency stop on
the dashboard. If someone opens a lid or hits the big red button, the
contactors open.

# That's it, more or less

This is the short version. The [[safety]] page on the wiki has the details,
and the [[VCM requirements]] page says what this means for the VCM hardware.

Next up is actually starting on the firmware.
