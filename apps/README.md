# Apps

`manager-core/` — the library of the manager, which updates the firmware of
the ECUs over CAN. It talks to the bus through the CAN/USB interface's host
library and shares the protocol crates in [`crates/`](../crates/) with the
firmware. Nothing in it draws or prints.

`manager-cli/` — the command line of the manager. Start it with
`just manager cli --help`.

`manager/` — the window of the manager, with GPUI and gpui-kit. It is not built
yet. The [manager wiki page](https://bladlus.se/wiki/manager/) describes its
design.

`display-sim/` — the driver display in a window (egui), for trying the graphics
without hardware. It runs the same crates as the firmware on simulated Aphid-CAN
messages. Start it with `just display simulate`.
