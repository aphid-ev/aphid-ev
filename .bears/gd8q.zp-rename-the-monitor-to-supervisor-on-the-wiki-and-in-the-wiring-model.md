---
id: gd8q.zp
title: Rename the monitor to supervisor on the wiki and in the wiring model
status: done
priority: P1
created: "2027-01-01T14:58:56.213055994Z"
updated: "2027-01-01T15:11:01.303426463Z"
tags:
  - site
  - wiring
depends_on:
  - gd8q.nh
attempts: 1
---

## Summary
Rename the page `monitor-firmware` to `supervisor-firmware` with every link to it, and update the text of the wiki, the placement drawing of the VCM and the comments in `wiring/`. Old blog posts keep their text, but their links must work.

## Verification
`just docs`. Check the anchors too.