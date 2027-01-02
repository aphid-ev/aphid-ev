# App guidelines

Every app is in the host workspace. The manager is one library with two
programs:

- `manager-core` is everything that is not about drawing or printing: bus
  access, parameter handling and the firmware update.
- `manager-cli` is the command line, for the user, scripts and agents. It must
  build without GPUI.
- `manager` is the window. It uses GPUI and gpui-kit, not egui. Both change
  quickly, so look their API up in the sources of the version in `Cargo.lock`.

`display-sim` is the driver display in a window and stays on egui.

- Keep both programs thin. Logic that the other program could need belongs in
  `manager-core`, where it is tested without a window.
- Use the shared crates in `crates/` for every message, parameter and protocol
  definition. Do not redefine IDs or layouts here.
- A `Session` owns the CAN interface. Code that only reads takes a `Listener`.
  Code that sends takes a `Claim`, which is a `Bus`, and drops it when it is
  done, because there is only one at a time.
- The core must be testable without hardware: write what sends against the
  `Bus` trait and test it against the ECUs in `manager_core::simulation`. They
  run the shared crates of the real ECUs. Give a node there what its firmware
  learns, and do not write a second fake.
- A build has firmware inside only when `MANAGER_FIRMWARE` is set, which
  `just manager package` does. `build.rs` in `manager-core` checks the images.
  Code and tests must work without them.
- A firmware update can leave an ECU without a valid application. Keep the
  update flow resumable and never skip verification steps to simplify the UI.
- Never open a real CAN interface or write to an ECU unless asked to. To try a
  command, run it with `just manager cli --simulate`. Use the real interface
  only when the user asks for it.
- Verify with `just host ci`.

## Rules for the window

- A new page is an entry in `PAGES` in `pages/mod.rs`. The navigation follows
  from it. A page gets its data from the `Connection`. An ECU that gets a table of
  parameters needs an entry for `Parameters` there, which a test checks.
- Something that replaces firmware goes through `Connection::start_update`. It
  claims the bus so that the window asks before it disconnects or closes, and
  it goes on whatever page is shown.
- All colours are in `assets/theme.json`. Read them with `cx.theme()`.
- Text from a `Label` can be checked in a headless test. See `TestWindow` in
  `test_window.rs`.
- Look at a change with `just manager screenshots <directory>`, which needs no
  display and uses the simulated car. Add what you build to
  `examples/screenshots.rs` when it is not a page of its own.

## Rules for the command line

Every command of `manager-cli` follows these, so that a script or an agent can
use it. The types for them are in `output.rs` and `connection.rs`.

- The result goes to stdout. Progress, questions and errors in text go to
  stderr. With `--json`, stdout has one JSON document, also for an error. The
  structs of the JSON are in `manager-cli`, not in `manager-core`.
- The exit codes are 0 for success, 1 for a failure, 2 for wrong arguments, 3
  when it cannot connect to the car and 4 when a confirmation is missing.
- It cannot connect when there is no interface, when another program has it, or
  when no ECU that the command needs answers. It does not wait for an interface.
- A command that changes an ECU says what it will change and asks, before it
  connects. `parameters restore` and `update` have to read the ECUs first to
  know that. `--yes` answers for the user. Without it and without a terminal the
  command changes nothing. An agent passes `--yes` without `--simulate` only
  when the user has asked for that change.
- Every command takes `--simulate`, and its output then says so.
- The tests run the program, always with `--simulate` or with `bus --replay`.
