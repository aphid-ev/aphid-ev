# ECU guidelines

Applies to everything under `ecus/`. The bootloader has additional rules in
`bootloader/AGENTS.md`.

## Firmware

- Each firmware is its own cargo workspace with its own `Cargo.lock` and
  `.cargo/config.toml` (target, runner). It sits in `firmware/`, except on
  the VCM, which has one per MCU in `firmware/main` and `firmware/supervisor`.
  Run cargo from inside the workspace, or use `just <ecu> build | check`. Do
  not add firmware crates to the root workspace.
- The VCM firmwares run behind the bootloader, and so will that of the BMS. Such
  a firmware has its own `memory.x` at the application offset, which includes
  `image_header.x` from `crates/boot-protocol`. It calls `image_header!` with its
  ECU type, and its `build` recipe seals the image with `seal.just`. It does not
  use embassy's `memory-x` feature.
- The display links at `0x08000000` until its chip has a bootloader, task
  `c89b.rq`. The CAN/USB interface has none.
- Application firmware is `no_std` Rust on embassy.
- Keep the binary thin: peripheral setup, task spawning and glue. Behaviour
  (state machines, limits, protocol handling) goes in a `crates/` library with
  host tests. If logic is hard to test, move it out of the firmware crate
  first.
- `common/` is a library for the binaries, with its own workspace. It holds
  setup code that is identical on every ECU and cannot be tested on the host.
  Behaviour stays in `crates/`, and pins stay in the `board.rs` of each binary.
  It selects no chip; `just common check` lints it for one.
- Only the step loop in `common/` feeds the watchdog. A task that must not stop
  reports through a `Vital` from `ecu-core`.
- CAN messages, parameters and the bootloader protocol come from the shared
  crates. Never hard-code an ID or layout in a firmware.
- Shared crates are relative path dependencies on `crates/<name>`. Keep
  embassy and HAL versions aligned across the firmwares when bumping one.
- No `unwrap`/`expect`/panicking indexing on paths that run while the vehicle
  is driving or charging. Handle the error and enter a defined fault state.
- A firmware must build with `just <ecu> build` before a change is done. There
  is no hardware in CI, so say what was and was not verified on a real board.
- Do not run `flash` recipes or probe-rs unless asked to.

## Hardware

- One KiCad project per board, each a complete snapshot of that board. Do
  not share hierarchical sheets or design blocks between boards: a circuit
  used on several boards is copied into each, so a board changes only when
  its own files do. Symbols and footprints are shared, through the `aphid`
  library in `ecus/libraries`, referenced by a `${KIPRJMOD}`-relative path.
- KiCad 10 projects. Treat `.kicad_sch` and `.kicad_pcb` as read-only: read
  them to answer questions, but layout and schematic changes are made in
  KiCad by the user. The exception is a rename of something that exists, such
  as a net or a sheet, which an agent may do in the files while the project is
  closed in KiCad. Export the netlist, ERC and DRC with `kicad-cli` before and
  after, and check that only names differ.
- Boards are 4-layer unless routing needs six. Each project's
  `<name>.kicad_dru` is a symlink to a shared rule file in `ecus/`:
  `pcb-4layer.kicad_dru` by default, which any mainstream prototype fab can
  make at its standard price, or `jlcpcb-4layer.kicad_dru` or
  `jlcpcb-6layer.kicad_dru` for a board that needs JLCPCB's tighter limits.
  Edit the shared file, not the rules in Board Setup.
- `just <ecu> erc` and `just <ecu> drc` run the rule checks;
  `just <ecu> export` writes schematics to `site/static/generated/hardware/`.
- Fabrication outputs and exports are not committed. `just fab <board>` builds
  the files to order a board from JLCPCB, and checks that they are complete.
- The title block of every sheet and of the board holds the revision, one
  capital letter. The silkscreen shows it with `${REVISION}`. The first change
  after a release sets the next letter.
- Every part that JLCPCB mounts has its part number in the `JLCPCB` field. A
  part the user mounts is marked "Do not populate". A test point is excluded
  from the BOM and from the position files.
- `jlcpcb-placement.tsv` has the parts whose footprint at JLCPCB has another
  rotation or origin than the one in KiCad. `just fab` applies it to every
  board. It has only parts that were seen in JLCPCB's preview.
- The pin assignment in the schematic is the reference. When firmware pin
  mappings and the schematic disagree, report it; do not pick one silently.
- A firmware must state which board revisions it supports. Board revisions
  are tagged as in the root `AGENTS.md`.
