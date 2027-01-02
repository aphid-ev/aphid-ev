---
title: Can I speak to the manager?
slug: manager-app
author: lhelge
created: 2027-01-02
image: /static/blog/manager.webp
description: The car gets an app for the computer. It finds the control units, changes their settings, updates their firmware and shows what they say to each other. So far it has only met a simulated car.
tags: [blog, software, canbus]
draft: false
---

When I [[one-repository|moved everything into one repository]], the directory
for a desktop app was empty. Now there is an app in it. It is called
[[manager|the manager]], and it is how we will talk to the control units in the car.

A modern car has a diagnostic socket and a workshop with a computer that fits
it. We have to make both ourselves. The socket is the
[[can-usb|CAN/USB interface]], and the manager is what runs on the computer.

None of our boards exist yet, so everything in the pictures comes from a
simulated car. The app says so in a big orange strip, so that nobody mistakes
it for the Beetle.

# Who is there?

The first thing the app does is to ask every control unit, or ECU, for its
version. In this picture I have made life difficult for it:

![The list of ECUs in the manager, where one has a version that does not fit, one does not answer and one is in its bootloader](/static/blog/manager_ecus.webp)

The front [[bms|BMS]] has firmware that doesn't fit with the others, the rear
one is switched off and the [[display|driver display]] has no firmware at all. Each row says
what is wrong and what to do about it.

# Tuning from the passenger seat

The [[vcm|VCM]] decides how much torque the motor gives. It has
[[parameters|26 parameters]], such as the maximum torque, the gear ratio and the size of the
tyres. We will not get them right at the desk. The plan is that one of us
drives while the other sits in the passenger seat with a laptop.

![The parameters of the VCM, with some changes that are not saved and one that was refused](/static/blog/manager_parameters.webp)

A new value is used at once, but the VCM forgets it when it goes to sleep,
unless we save it. If a change makes the car horrible to drive, we stop, turn
the key off and wait 15 seconds, and the saved values are back.

The VCM has the last word. In the picture it has refused a speed limit that
doesn't fit together with another one. It also refuses to let anybody type in the
positions of the [[accelerator|accelerator pedal]]. Those are measured with the real pedal, and
only while the [[contactors|main contactors]] are open and the motor has no power.

# Listening in

The control units send each other messages all the time. The app shows them
with names and units instead of only bytes:

![The messages on the CAN bus, where the ones from the rear BMS have stopped](/static/blog/manager_bus.webp)

The rear BMS is still switched off here, so its messages are red and its last
values are crossed out. An old value that looks like a new one is worse than
no value.

Everything on the bus can be recorded to a file and played back in the app
later. If something strange happens on the road, we can look at it at home.

# New firmware without a screwdriver

Once the control units are mounted in the car, I don't want to take them out
to change the firmware. The app sends it over the same cable to
[[bootloader|the bootloader]] in each unit, one at a time.

![An update that has stopped at the front BMS, with the steps to continue](/static/blog/manager_update.webp)

This is what it looks like when it goes wrong. The page says which units are
done, which are not and what to try, because that is hard to remember in a
cold garage. The update can then continue with the unit where it stopped.

# A car made of software

The simulated car is more than a way to make pictures. Its VCM handles the
parameters with the same code that will run in the real one, so the app is
tested against the real rules. It can also do things that are hard to
arrange with a real car, like losing its power in the middle of an update. The
tests do that on every change.

There is also a command line that does the same things as the window. It is for
scripts, and for Claude, which has done most of the typing here too. It asks
before it changes anything in the car:

```text
$ manager-cli --simulate parameters write -n 0 8 165000
This sets "maximum torque forward" in node 0 (Bus master, the VCM main MCU)
of the simulated car to 165000 mNm. The ECU uses it at once.
```

# What's missing?

The pages for driving, batteries and faults are only designed so far. The one
for driving will have live plots. I have tried a plot with made-up data on my
MacBook, and it runs smoothly.

What is missing the most is something real to connect to. None of the boards
are ordered yet. The CAN/USB interface is needed first, and then a control unit
that answers. Until then, the manager only takes complaints from a simulated
car.
