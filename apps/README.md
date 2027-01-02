# Apps

`manager-core/` — the library of the manager, which updates the firmware of
the ECUs over CAN. It talks to the bus through the CAN/USB interface's host
library and shares the protocol crates in [`crates/`](../crates/) with the
firmware. Nothing in it draws or prints.

`manager-cli/` — the command line of the manager. Start it with
`just manager cli --help`.

`just manager package` builds the command line and the window with the firmware
of the ECUs inside, in `target/manager-package`. It needs the Arm target that the
firmwares need. Every other build has no firmware inside.

`manager/` — the window of the manager, with GPUI and gpui-kit. It connects,
lists the ECUs, updates their firmware and edits their parameters. The pages for
live data are not built yet. The [manager wiki page](https://bladlus.se/wiki/manager/)
describes its design. Start it with `just manager run`. `just manager plot` shows the live
plot with made-up data and prints the time per frame. `just manager screenshots
<directory>` writes a picture of every page. On Linux it needs the
libraries that `.github/workflows/host.yml` installs.

`display-sim/` — the driver display in a window (egui), for trying the graphics
without hardware. It runs the same crates as the firmware on simulated Aphid-CAN
messages. Start it with `just display simulate`.
