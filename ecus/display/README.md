# Driver display

The round display that replaces the car's speedometer. An STM32U5G9 drives
the panel over DSI and gets everything it shows from the VCM over CAN2. The
design is on the [display wiki page](../../site/content/wiki/display.md).

- `hardware/` — KiCad project for the board. Empty so far.
- `firmware/` — embassy firmware, a standalone cargo workspace. It is a
  starting point that logs a heartbeat and drives no pins, so it runs on any
  board.

The messages come from [`crates/can2`](../../crates/can2/).

Recipes: `just display build | check | flash | erc | drc | export | ci`.
