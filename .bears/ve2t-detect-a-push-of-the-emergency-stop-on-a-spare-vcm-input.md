---
id: ve2t
title: Detect a push of the emergency stop on a spare VCM input
status: cancelled
priority: P3
created: "2026-12-22T17:31:32.728521869Z"
updated: "2026-12-29T20:23:06.807979547Z"
tags:
  - wiring
  - vcm
---

## Summary
The emergency stop uses only its NC contact, in the HV interlock loop. A NO contact on the same button, wired to a spare VCM input such as IO 1, would let the main application tell a push of the button from any other break in the loop and show it on the display.

It is for diagnosis only. The interlock loop and the monitor open the contactors, and this input must not become part of that path.

## Component
`wiring/components/lv/e_stop.wb`, the VCM firmware and the `vcm` page.