# boot-image

Seals a linked application ELF for the bootloader: fills in the length and
CRC of its image header, writes the sealed header back into the ELF, and
writes the raw image for flashing over CAN. Prints the version and the type
of ECU the image is for.

```sh
cargo run -p boot-image -- <elf> [-o <bin>]
```

The library also checks a sealed image before it goes into the manager, see
`just manager package`.

The header format is specified on
[the wiki](https://bladlus.se/wiki/bootloader/#image-header).
