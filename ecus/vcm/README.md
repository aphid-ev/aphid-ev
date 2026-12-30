# VCM

Vehicle control module: the car's main controller. It has two MCUs, a main
STM32G491 for vehicle control and an STM32G431 monitor that supervises it.

- `hardware/` — KiCad project for the board, `aphid-vehicle-controller`.
- `firmware/main/` — embassy firmware for the main MCU.
- `firmware/monitor/` — embassy firmware for the monitor MCU.

Each firmware is a standalone cargo workspace. The monitor's supports revision A
of the board, with its pins in `src/board.rs`. It has not run on a board yet. The
main MCU's is a starting point that runs its application without inputs or
outputs. It drives no pins, so it runs on any board revision with the 16 MHz
crystal. No revision has been tagged yet. The clocks and the step loop are in [`ecus/common`](../common/). The main MCU's logic lives in
[`crates/vcm-control`](../../crates/vcm-control/), the monitor's in
[`crates/vcm-supervisor`](../../crates/vcm-supervisor/), and what both use in
[`crates/vcm-common`](../../crates/vcm-common/) and
[`crates/ev-can`](../../crates/ev-can/).

Recipes: `just vcm build | check | erc | drc | export | ci`, and
`just vcm flash main` or `just vcm flash monitor`.
