---
id: gd8q.nh
title: Rename the monitor nets and sheet of the VCM board
status: done
priority: P1
created: "2027-01-01T14:58:56.190508494Z"
updated: "2027-01-01T15:10:10.024762856Z"
tags:
  - vcm
  - hw
depends_on:
  - gd8q.6w
attempts: 1
---

## Summary
Use `SPV` in place of `MON` in the net names, `+3V3_SPV` for `+3V3_MON` also in the `aphid` symbol library, and `supervisor.kicad_sch` for the sheet. The pin tables in both `board.rs` follow.

## Implementation notes
Agents may do this one, see the decisions of the epic. Keep the project closed in KiCad meanwhile. Export the netlist, ERC and DRC before and after with `kicad-cli`, and compare them with the names mapped.

## Acceptance criteria
- [ ] The netlists before and after have the same pins in every net.
- [ ] ERC and DRC report the same violations, and no track, footprint or part has moved.