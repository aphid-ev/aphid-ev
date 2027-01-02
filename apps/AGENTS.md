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
- A firmware update can leave an ECU without a valid application. Keep the
  update flow resumable and never skip verification steps to simplify the UI.
- Never open a real CAN interface or write to an ECU unless asked to.
- Verify with `just host ci`.
