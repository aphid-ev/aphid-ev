# Aphid EV

Everything that goes into the electric conversion of a classic VW Beetle:
documentation, wiring, ECU hardware and firmware, and the desktop tooling to
manage it.

The documentation site at <https://bladlus.se> is built from [`site/`](site/)
and is the single source of truth for the project. READMEs in this repository
only say what a directory is and how to build it.

## Layout

| Path | What |
| --- | --- |
| [`site/`](site/) | Blog and wiki for bladlus.se, built with [aphid](https://aphid.lhelge.se) |
| [`wiring/`](wiring/) | Vehicle schematics and harness drawings, built with [wirebug](https://github.com/LHelge/wirebug) |
| [`crates/`](crates/) | Shared `no_std` Rust crates used by firmware and host code |
| [`ecus/`](ecus/) | One directory per ECU: KiCad hardware and Rust firmware side by side |
| [`apps/`](apps/) | Desktop application for managing the ECUs over CAN |
| [`tools/`](tools/) | Small host-side CLIs used by the build |

aphid and wirebug are developed in their own repositories; this repository
only uses them.

## Working in the repository

All tasks go through [`just`](https://just.systems). CI runs the same recipes.

```sh
just                  # list every recipe, including per-component modules
just host ci          # format, lint and test the host workspace
just vcm build        # build one ECU's firmware
just vcm export       # export one ECU's schematics for the site
just site serve       # live-reload the site
just docs             # generate all artifacts and build the site
just ci               # everything CI runs
```

Required tools: a Rust toolchain via rustup, `just`, `aphid`, `wirebug`,
KiCad 10 (`kicad-cli`) and `probe-rs` for flashing. `just install-aphid` and
`just install-wirebug` install the versions CI uses.

## Rust workspaces

The root `Cargo.toml` is the host workspace: everything that runs on a desktop,
plus the shared crates so their tests run on the host. Each firmware is its own
small workspace with its own target, linker script, profiles and lock file, and
depends on the shared crates by path.

## Releases

Components are versioned and tagged separately: `<component>-fw-vX.Y.Z` for
firmware, `<component>-hw-revX` for board revisions and `manager-vX.Y.Z` for
the desktop app.

To order a board from JLCPCB:

1. Build the files with `just fab can-usb` and upload them to JLCPCB. Check
   the preview, above all the rotation of the ICs. If a part is placed wrong,
   add it to `ecus/jlcpcb-placement.tsv` and build the files again.
2. Push the tag, such as `can-usb-hw-revA`. The hardware release workflow
   creates a draft release with the Gerbers, the BOM, the placement file and
   the schematic.
3. Order with the files from the draft, then publish it. Note in the release
   if JLCPCB mounted another part than the one in the BOM.

## License

Copyright 2024-2026 The Aphid EV contributors.

| What | License |
| --- | --- |
| Hardware: `ecus/*/hardware/`, the shared design rules in `ecus/` and `wiring/`, with the drawings made from them | [CERN-OHL-P-2.0](LICENSE-CERN-OHL-P) |
| Text and images of the site: `site/content/`, `site/static/blog/` and `site/static/images/` | [CC-BY-4.0](LICENSE-CC-BY) |
| Everything else, including all code | [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option |

These are not covered:

- The name Aphid EV and the logo.
- The symbols and footprints in `ecus/libraries/`. Some may be adapted from the
  [KiCad libraries](https://www.kicad.org/libraries/license/), which are
  CC-BY-SA-4.0 with an exception for designs that use them.
- Files from others, which keep their own license: Mermaid in
  `site/theme/static/js/`, the icons in `site/static/socials/` from
  [Feather](https://github.com/feathericons/feather) (MIT, Copyright 2013-2023
  Cole Bemis), the panel driver `ecus/display/firmware/src/kit_panel.rs` from
  STMicroelectronics (BSD-3-Clause), the font Barlow Condensed in
  `crates/display-ui/assets/fonts/` ([OFL-1.1](crates/display-ui/assets/fonts/OFL.txt)),
  the fonts Bitter, Work Sans and JetBrains Mono in `apps/manager/assets/fonts/`
  (OFL-1.1, with their texts beside them),
  and the agent skills in `.claude/skills/unslop/`, `site/.claude/` and
  `wiring/.claude/`.

The design has a high-voltage battery and is not finished or tested. All
licenses here exclude warranty and liability.

Unless you say otherwise, a contribution you submit is licensed under the
license of the files it changes, without other terms.
