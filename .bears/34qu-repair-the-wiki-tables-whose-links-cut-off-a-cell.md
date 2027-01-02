---
id: 34qu
title: Repair the wiki tables whose links cut off a cell
status: open
priority: P2
created: "2027-01-02T12:34:15.924558620Z"
updated: "2027-01-02T12:34:15.924558620Z"
tags:
  - site
---

## Summary
A wiki link with its own text, `[[slug|text]]`, ends a table cell at the `|`. The rest of the cell, and the cells after it, are missing or wrong on the built page. `site/AGENTS.md` forbids such links in a table, but `just site build` does not notice them.

## Component
`site/`.

## Acceptance criteria
- [ ] No table row in `site/content/` has a link with a `|` in it. On 2027-01-02 there were 13 such rows, in the wiki pages `parameters`, `bootloader`, `aphid-can`, `bms` and `main-firmware`.
- [ ] The built pages show the whole text of those rows.

## Implementation notes
- This finds the rows: `grep -rnE '^\|.*\[\[[^]|]*\|[^]]*\]\]' site/content`.
- Use the bare form `[[slug]]` in the cell, or plain text with the link in a sentence beside the table.
- The row about the VCM supervisor in `bootloader` describes what happens to the contactors during an update. Do not change its meaning.

## Verification
`just site build`, and a look at the tables in `site/dist/`.
