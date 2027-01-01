# VCM

Vehicle control module: the car's main controller. It has two MCUs, a main
STM32G491 for vehicle control and an STM32G431 supervisor that checks it and can stop it.

- `hardware/` — KiCad project for the board, `aphid-vehicle-controller`.
- `firmware/main/` — embassy firmware for the main MCU.
- `firmware/supervisor/` — embassy firmware for the supervisor MCU.

Each firmware is a standalone cargo workspace. Both support revision A of the
board, with their pins in `src/board.rs`. Neither has run on a board yet, and no
revision has been tagged. The clocks and the step loop are in
[`ecus/common`](../common/). The main MCU's logic lives in
[`crates/vcm-control`](../../crates/vcm-control/), the supervisor's in
[`crates/vcm-supervision`](../../crates/vcm-supervision/), and what both use in
[`crates/vcm-common`](../../crates/vcm-common/) and
[`crates/ev-can`](../../crates/ev-can/).

Recipes: `just vcm build | check | erc | drc | export | ci`, and
`just vcm flash main` or `just vcm flash supervisor`. Both run behind the
[bootloader](../bootloader/), which has to be on the MCU first:
`just bootloader flash vcm-main` or `just bootloader flash vcm-supervisor`. The
build writes the image for an update over CAN next to the ELF, as `vcm-main.bin`
and `vcm-supervisor.bin`.
