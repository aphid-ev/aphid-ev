# Driver display

The round display that replaces the car's speedometer. An STM32U5G9 drives
the panel over DSI. It gets what it shows from the VCM over Aphid-CAN, except the
turn signal lamp, which has an input of its own. The design is on the
[display wiki page](../../site/content/wiki/display.md).

- `hardware/` — KiCad project for the board. Empty so far.
- `firmware/` — embassy firmware, a standalone cargo workspace. It runs only on
  ST's development kit STM32U5G9J-DK1 and shows the dial on the kit's own
  screen, with simulated messages in place of Aphid-CAN. It uses the branch
  `stm32u5-gfxmmu` of [LHelge/embassy](https://github.com/LHelge/embassy),
  which adds DSI support for the STM32U5.

The messages come from [`crates/aphid-can`](../../crates/aphid-can/).

Recipes: `just display build | check | flash | simulate | erc | drc | export | ci`.
