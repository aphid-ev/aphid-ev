---
id: ayys.hc
title: Release the files to order a board from a tag
status: done
priority: P1
created: "2026-12-29T23:41:05.863667560Z"
updated: "2026-12-29T23:43:27.155337085Z"
tags:
  - can-usb
  - hw
  - ci
attempts: 1
---

## Summary
Pushing a tag such as `can-usb-hw-revA` builds everything JLCPCB needs to make and assemble the board, and attaches it to a draft GitHub release. The CAN/USB interface is the first board. The other boards use the same recipe and workflow.

## Decisions
Approved by the user on 2026-12-30:
- A revision is one letter for one set of released files. Any change to the Gerbers, the BOM or the placement file takes the next letter. There are no minor numbers. An equivalent part chosen for stock at the order keeps the letter and is noted in the release.
- The title blocks hold the revision. The silkscreen shows it with `${REVISION}`.
- The boards of the BMS have their own tags: `bms-master-hw-revX` and `bms-slave-hw-revX`.
- A part marked "Do not populate" is not mounted by JLCPCB.
- The user pushes the tag, orders from the draft release and publishes it after the order.
- Parts that JLCPCB's preview shows wrong are corrected in `ecus/jlcpcb-placement.tsv`, by part number, for all boards. The first six are from the preview of the CAN/USB board.

## Acceptance
- [x] `just fab can-usb` writes the Gerbers and drill files in a zip, the BOM, the placement file and the schematic PDF.
- [x] The recipe fails when ERC or DRC fails, when the schematic and the board differ, when the title blocks have different revisions, when a part to be mounted has no JLCPCB part number, and when the BOM and the placement file list different parts.
- [x] A tag that does not match the revision of the board fails.
- [x] One workflow serves every board.
- [x] `AGENTS.md`, the README and the order tasks describe the flow.