---
id: m97t
title: Generate the tables on the parameters wiki page from the crates
status: open
priority: P3
created: "2027-01-01T13:28:28.463466815Z"
updated: "2027-01-01T13:28:28.463466815Z"
tags:
  - site
  - crates
depends_on:
  - thmn.6f
---

## Summary
The `parameters` wiki page copies the commands and the status codes of the parameter protocol by hand, and has no list of the parameters themselves. Generate these tables with the tool from `thmn.6f`, so that nobody has to keep a copy up to date.

## Component
`crates/parameters`, `crates/vcm-control`, the table tool in `tools/`, the `parameters` wiki page.

## Acceptance criteria
- [ ] The tool writes the identifiers, the commands and the status codes of the protocol, with their meanings from the crate.
- [ ] The tool writes the parameters of the VCM: ID, name, unit, type, default, bounds and write access, from the table in the firmware.
- [ ] The wiki page includes them and holds no copy.
- [ ] A new parameter or code shows up on the wiki without another change. A code without a meaning does not compile.

## Implementation notes
- The parameters of the BMS can follow in the same way when `bms-control` has its table.

## Verification
`just host ci`, `just docs`.