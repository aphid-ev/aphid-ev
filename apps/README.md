# Apps

`manager/` — cross-platform desktop application (egui) for managing the ECUs
over CAN: reading and writing parameters, live data and firmware updates. It
talks to the bus through the CAN/USB interface's host library and shares the
protocol crates in [`crates/`](../crates/) with the firmware.

`display-sim/` — the driver display in a window, for trying the graphics
without hardware. It runs the same crates as the firmware on simulated Aphid-CAN
messages. Start it with `just display simulate`.
