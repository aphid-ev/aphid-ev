---
id: msjn.uk
title: Check the isolation barrier and the ratings of the BMS master's high-voltage plug
status: open
priority: P1
created: "2026-12-22T17:51:42.397146035Z"
updated: "2026-12-22T17:51:42.397146035Z"
tags:
  - bms
  - site
  - safety
---

## Summary
Set the working voltage, creepage and clearance for the board, and find out whether the ModICE header and the MX-150 plug can carry it. A header that is not rated for it changes the whole board, so this comes early.

## Component
`site/content/wiki/bms.md`. Other wiki pages only where this makes them untrue.

## Acceptance criteria
- [ ] The standard, pollution degree and material group, and the creepage and clearance they give for about 400 V between the pins of plug B and across the barrier. The user confirms the choice.
- [ ] The rating of the header and the plug from Cinch and Molex PS-33472-000-001. If no rating can be found, say so, write the question for the user to send to Cinch, and describe an alternative.
- [ ] A rough placement: plug B, the barrier, the isolated parts, the MCU and plug A.

## Implementation notes
`n7j9.nn` has the pin spacing and the pins to pull.

## Verification
- `just site build`. Use the `unslop` skill on the prose.
- Every value has its source: document, revision and page or table.
