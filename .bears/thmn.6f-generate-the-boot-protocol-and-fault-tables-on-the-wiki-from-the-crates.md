---
id: thmn.6f
title: Generate the boot protocol and fault tables on the wiki from the crates
status: open
priority: P3
created: "2026-11-22T09:23:05.912169916Z"
updated: "2027-01-01T13:28:28.476088557Z"
tags:
  - site
  - crates
attempts: 1
---

## Summary
The tables on the `bootloader` wiki page are copied by hand from `crates/boot-protocol`, against the site rule that facts defined in code are generated. The `faults` page is also written by hand, and a test compares it with `crates/can2`. The user decided on 2027-01-01 to generate both instead of finding out in CI that something was forgotten.

aphid 0.8.0 can include a generated Markdown file: `![[generated/file.md]]` on a line of its own, looked up in `include_dir`.

## Component
A tool in `tools/`, `crates/boot-protocol`, `crates/can2`, the `bootloader` and `faults` wiki pages, the justfiles and the workflow of the site.

## Acceptance criteria
- [ ] `aphid_version` is 0.8.0, and the aphid skills in `.claude/skills` are regenerated as `site/AGENTS.md` says.
- [ ] The tool writes the frame identifiers, the error codes, the image status, the ECU types and the node IDs from `boot-protocol`, and the fault tables from `can2`. The meaning of each is in the crate.
- [ ] The pages include the tables and hold no copy. The built pages have the same facts as before.
- [ ] A new code or fault shows up on the wiki without another change. One without a meaning does not compile.
- [ ] The test that compares the `faults` page with the crate is gone.
- [ ] The generated files are ignored by git. `just site build`, `just site serve` and CI make them first.
- [ ] The workflow of the site also runs when a crate with a table changes.

## Verification
`just host ci`, `just docs`, `actionlint`.