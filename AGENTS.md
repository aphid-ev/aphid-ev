# Aphid EV — repository guidelines

Monorepo for the electric conversion of a classic VW Beetle. It holds the
documentation site, the vehicle wiring model, ECU hardware (KiCad) and
firmware (Rust, Arm Cortex-M), shared Rust crates and a desktop management
app. Subdirectories have their own `AGENTS.md` with local rules; read the one
for the area you are changing.

## Ambition

This is a one-off car for leisure driving in the Swedish summer. It has to pass
the SFRO inspection for a rebuilt vehicle ("ombyggt fordon"). It is not a
product: there is no series production, EMC test or UL review.

- **Choose the simplest design that is safe.** Cost, part count and the time to
  build it count as much as performance.
- **Name the fault a protection is for.** Before adding a part, a check or a
  redundant channel, say which fault it handles and what already handles it.
  Leave it out if the answer is "nothing new".
- **Do not require automotive grade parts or compliance with a standard** for its
  own sake. Use standards as guidance for safe values, and buy what is in stock.
- **Do not save on protection against electric shock, fire or unintended
  torque.** Not everyone who works on the car is trained for high voltage. If a
  simplification touches one of these, explain the risk and let the user decide.
- **Say so when something looks overengineered**, also when it is already
  decided or documented.

## Map

- `site/` — aphid site published at bladlus.se. The single source of truth for documentation.
- `wiring/` — wirebug model of the vehicle's electrical system.
- `crates/` — shared `no_std` crates (CAN protocol, parameters, bootloader protocol). Members of the host workspace.
- `ecus/<name>/hardware/` — KiCad projects. `ecus/<name>/firmware/` — a standalone cargo workspace per firmware.
- `ecus/common/` — setup code shared by the ECU firmwares: clocks, CAN, the step loop and its watchdog.
- `ecus/bootloader/` — bootloader shared by all ECUs, plain Rust without embassy.
- `ecus/can-usb/host/` — host-side USB library for the CAN/USB interface (host workspace member).
- `apps/manager-core/` — library of the manager: firmware updates and later parameters and live data over CAN.
- `apps/manager-cli/` — command line of the manager, for scripts and agents.
- `apps/manager/` — window of the manager (GPUI and gpui-kit). It connects, lists the ECUs, updates their firmware, edits their parameters, and shows and records the bus; the other pages are not built yet.
- `apps/display-sim/` — the driver display in a window on the PC, with simulated Aphid-CAN messages.
- `tools/` — host CLIs used by the build.

aphid and wirebug live in their own repositories. Do not vendor or patch them
here. If one of them lacks a capability, say so instead of working around it.

## Commands

Use `just` for everything; run `just` to list recipes. CI runs the same
recipes, so a change that passes `just <component> ci` locally passes CI.

- `just host ci` — fmt, clippy and tests for the host workspace.
- `just <ecu> build | check | flash` — firmware (`can-usb`, `vcm`, `bms`, `display`).
  `just vcm flash` takes the MCU: `main` or `supervisor`.
- `just <ecu> erc | drc | export` — KiCad checks and schematic export.
- `just fab <board>` — the files to order a board from JLCPCB, in `fab/`.
- `just bootloader ci` — build the bootloader for every board.
- `just manager run` — the manager's window. `just manager cli <arguments>` is its command line, see `--help`.
  `just manager package` builds both with the firmware of the ECUs inside.
- `just wiring check | render` and `just site build | serve`.
- `just docs` — generate all artifacts and build the site.

Add new tasks as recipes, not as steps in a workflow file. Workflows only
install tools, restore caches and call `just`.

### Which checks a change needs

| Changed | Run |
| --- | --- |
| `crates/` | `just host ci`, then `just <ecu> build` for every firmware that uses the crate and `just bootloader ci` if the bootloader does |
| `apps/`, `tools/`, `ecus/can-usb/host/` | `just host ci` |
| `ecus/<ecu>/firmware/` | `just <ecu> ci-firmware` |
| `ecus/<ecu>/hardware/` | `just <ecu> ci-hardware` |
| `ecus/common/` | `just common ci`, then `just <ecu> build` for every firmware that uses it |
| `ecus/bootloader/` | `just bootloader ci` |
| `wiring/` | `just wiring check` |
| `site/` | `just site build`, or `just docs` when the page embeds generated artifacts |
| a `justfile`, `.github/` | the recipes you changed, and `actionlint` for workflows |

## Rules

- **Vertical changes are atomic.** A change to a CAN message, parameter or
  protocol updates the shared crate, every firmware and host user, and the
  documentation in the same commit.
- **Documentation lives in `site/`.** Keep READMEs to what a directory is and
  how to build it. Do not write design documentation elsewhere. Use the
  `unslop` skill on documentation prose you write.
- **Generated files are not committed.** Schematic exports and wiring renders
  land in `site/static/generated/` and tables from the shared crates in
  `site/includes/generated/`. Both are ignored and rebuilt by CI.
- **Never flash, power or otherwise drive hardware unless asked to.** `flash`
  recipes are for the user to run.
- **The VCM and BMS are safety-relevant.** Call out any change that touches
  contactor control, precharge, current or voltage limits, or fault handling,
  and cover it with a host test.
- **Logic is tested on the host.** Put behaviour in a `crates/` library with
  tests; keep firmware binaries to wiring peripherals and tasks together.
- **Mind the license.** The README says which license covers which directory.
  A new crate sets `license.workspace = true`, or in a standalone workspace
  `license = "MIT OR Apache-2.0"`. Do not copy in code, drawings or tables
  under a license that does not allow it, such as the GPL.
- When adding a component, add its `just` module to the root `justfile` and a
  workflow with path filters under `.github/workflows/`.

## Rust code

These hold for every Rust crate here: `crates/`, the firmwares, the
bootloader, `apps/` and `tools/`.

- **Behaviour lives on types and traits.** Put logic in a method or an
  associated function of the type it concerns, such as
  `Supervisor::may_activate`, not in a free function beside the type.
- **Use the standard traits where they fit.** Units do arithmetic through
  `Add` and `Mul`, as `Millivolts * Fraction` does. Conversions between
  types are `From` and `TryFrom`. A constructor from a raw number keeps a
  name that gives its unit, like `Duration::from_millis`.
- **Use newtypes where they make the code easier to read.** `Millivolts`,
  `Instant` and `Duration` put the unit in the signature, so a voltage
  cannot be passed as a time. Leave a plain integer plain when its name
  already says what it is, like a counter.
- **Make illegal states unrepresentable, with care.** Prefer an enum whose
  variants carry their data, like `SupervisorState::Fault(SupervisorFault)`, over
  flags and options that must agree. Stop when the types are harder to
  read than the check they replace. A value from outside, such as a CAN
  frame or a parameter, is checked where it is decoded.
- **Remove duplication with generics before macros.** `Link<R>` is one
  type for both ends of the serial link. A macro, and a procedural macro
  most of all, hides the code a reviewer has to read. Use one only where
  generics and traits cannot express the code.
- **A module with submodules is `torque/mod.rs`**, not a `torque.rs` beside the
  `torque/` directory.
- **Unit tests are in the same file as the logic they test**, in a
  `#[cfg(test)] mod tests` at the end. Tests that use only the public API of
  a crate are in its `tests/` directory.

## Task tracking

Work is tracked with [Bears](https://github.com/LHelge/bea-rs): tasks are
Markdown files under `.bears/`, committed with the code they describe. Bears
is registered as an MCP server in `.mcp.json`; use its tools, or the `bea`
CLI when the server is not connected. The CLI's commands are listed in
`.claude/skills/bears-planning/references/cli-fallback.md`.

- `list_ready` shows tasks whose dependencies are done. Pick from there.
- `start_task` before working on a task; `release_task` if you stop without
  finishing, so it returns to the pool.
- A task is closed by the pull request that does its work. When the work is
  done, `complete_task` and commit the task file on the same branch before
  the pull request is opened, so that merging it closes the task. The user's
  review of the pull request is the review of the task. Do not leave a
  finished task `in_progress` or in `review` for a later commit.
- Use `review_task` only for work that does not go through a pull request
  and needs the user's review before it counts as done.
- `create_task` for follow-up work you find but should not do now. Use
  `propose_task` when unsure it belongs in the backlog.
- Group a vertical feature as an epic with one child task per component, and
  record ordering with dependencies.
- Task IDs are hierarchical (`a1b` → `a1b.c2`). Moving a task or deleting an
  epic renames tasks; use the IDs from the returned `renamed` map.
- A high `attempts` count on a task means earlier tries failed. Take a
  different approach or ask.
- Reference the task with a `Task: <id>` trailer, and commit the task file's status
  change together with the work.
- Tag a task `manual` when only the user can do it: KiCad schematic or layout
  work, flashing, anything measured on a bench or in the car, ordering parts,
  releases. Agents never start a `manual` task.
- When a finished task or epic is worth a status update on the blog, such as a
  board that is ordered or works, a part mounted in the car or a finished
  milestone, remind the user to write a post and suggest what it could cover.
- Plan with the `bears-planning` skill. `/implement-epic <id>` runs a planned
  epic to a pull request with one `task-implementer` and one `task-reviewer`
  subagent per task.

## Commits and releases

Conventional Commits: `type(scope): summary`. One logical change per commit.

- **Types:** `feat`, `fix`, `perf`, `docs`, `refactor`, `test`, `build`, `ci`,
  `chore`. Wiki pages and blog posts are both `docs(site)`.
- **Scopes**, from this list only: `site`, `wiring`, `crates`, `can-usb`,
  `vcm`, `bms`, `display`, `bootloader`, `manager`, `ci`, `repo`. KiCad work
  takes the unit's scope with `-hw`: `fix(bms-hw): …`. A commit that spans
  components takes the scope where the change originates, usually `crates`.
- **Breaking (`!`)** means a change that an older unit or manager cannot work
  with: to a CAN message, the meaning of a parameter, the parameter or the
  bootloader protocol, or the flash layout. A new parameter and a new message
  are not breaking. Add a `BREAKING CHANGE:` footer that says which units must
  be reflashed and in what order.
- **Task reference** as a trailer on its own line: `Task: a1b.c2`.
- Write the subject for someone reading release notes. Release notes are
  generated per component with `just changelog <component>`, which selects
  commits by the paths they touch, not by scope.

Branches are `<type>/<short-slug>`, with the epic ID appended when there is
one. Code reaches `main` through a pull request, merged by rebase: no merge
commits and no squashing, so the per-component commits survive. Site content,
small fixes and planning changes that touch only `.bears/` may be committed to
`main` directly.

Tags are per component and never moved:

- `<unit>-fw-vX.Y.Z` and `bootloader-fw-vX.Y.Z` for firmware, `manager-vX.Y.Z`
  for the app. See "Versions" below.
- `<unit>-hw-revX` for a board, and `bms-master-hw-revX` and `bms-slave-hw-revX`
  for the two boards of the BMS. X is one capital letter.

A board revision is one set of released files. Any change to the Gerbers, the
BOM or the placement file takes the next letter, and there are no minor
numbers. An equivalent part chosen for stock at the order keeps the letter and
is noted in the release.

The user pushes the tag. `hardware-release.yml` then builds the files with
`just fab <tag>` and attaches them to a draft release. The user orders from the
draft and publishes it after the order, so the tag is on the exact commit whose
files were sent to fabrication.

### Versions

The VCM main and supervisor, the BMS, the display and the manager share one
major version, so that the manager can tell whether the units in the car fit
together.

- A breaking change raises the major version of all of them in the same commit.
  Minor and patch versions are their own. A new parameter is a minor change.
- Below 1.0.0 the minor version takes the place of the major one: a breaking
  change raises it in all of them, and a new parameter raises the patch version.
  No such version is promised to work with one that has another minor version.
- The bootloader and the CAN/USB interface have versions of their own.
- `just host versions` checks this, and is part of `just host ci`.

Agents never create tags or releases.

Images committed to `site/` are resized web formats (JPEG, WebP or PNG, at
most 2000 px on the long side). No originals, no Git LFS.
