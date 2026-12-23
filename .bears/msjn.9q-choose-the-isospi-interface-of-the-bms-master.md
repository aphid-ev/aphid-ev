---
id: msjn.9q
title: Choose the isoSPI interface of the BMS master
status: done
priority: P1
created: "2026-12-22T17:51:42.346758874Z"
updated: "2026-12-23T13:13:05.728941318Z"
tags:
  - bms
  - site
  - safety
attempts: 1
---

## Summary
Choose the circuit between the MCU and the first cell module.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [x] L9963T with its supply, strapping and SPI connection, and an isoSPI transformer that is rated for the pack voltage. ST names the ESMIT-4180/A.
- [x] One chain with one L9963T, as the user decided. A broken wire or a silent module is detected within the 500 ms limit.
- [x] The time to read 48 cells and all NTCs from six modules, against the 10 ms status and the 500 ms limit for a lost measurement.
- [x] How the master wakes the modules and puts them to sleep.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.
