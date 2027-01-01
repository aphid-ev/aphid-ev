---
id: gd8q.6w
title: Rename the monitor firmware and its bootloader board to vcm-supervisor
status: done
priority: P1
created: "2027-01-01T14:58:56.168753800Z"
updated: "2027-01-01T15:09:44.399529638Z"
tags:
  - vcm
  - bootloader
  - ci
depends_on:
  - gd8q.pm
attempts: 1
---

## Summary
Move `ecus/vcm/firmware/monitor` to `ecus/vcm/firmware/supervisor` and name its package `vcm-supervisor`. The bootloader feature, the justfiles, the workflow and the READMEs follow, so the user runs `just vcm flash supervisor` and `just bootloader flash vcm-supervisor`.

## Verification
`just vcm ci-firmware`, `just bootloader ci` and `actionlint`.