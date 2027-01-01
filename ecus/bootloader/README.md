# Bootloader

CAN bootloader shared by the ECUs. Plain `no_std` Rust without embassy to keep
it small: the STM32G4 PAC and the `fdcan` crate, in the first 8 KiB of flash.
One source tree builds for each board through a cargo feature, which sets the
node ID, drives the pins the board needs and selects the chip. CAN is FDCAN1 on
PB8 and PB9 on every board. The boards are listed in the `justfile`.

| Feature | Chip | Flash | Node ID |
| --- | --- | --- | --- |
| `vcm-main` | STM32G491xE | 512 KiB in 2 KiB pages | 0 |
| `vcm-supervisor` | STM32G431 | 128 KiB in 2 KiB pages | 4 |
| `bms` | STM32G491xE | 512 KiB in 2 KiB pages | 1 in the front pack, 2 in the rear |

`can-echo/` is a minimal application for testing a flash over CAN. It links
at the application offset, `0x08002000`, and echoes every frame it receives,
so a successful flash shows up on the bus. It is its own cargo workspace.
`build-echo` seals its image header with `tools/boot-image` and writes the
raw image next to the ELF as `can-echo.bin`. The bootloader only starts a
sealed image.

```sh
just bootloader build <board>              # one board
just bootloader flash <board>              # put it on a board, with a debug probe
just bootloader build-echo                 # the test application, sealed
just bootloader ci                         # fmt, lint and build all of it
```

The update protocol is defined in
[`crates/boot-protocol`](../../crates/boot-protocol/) and specified on
[the wiki](https://bladlus.se/wiki/bootloader/).
