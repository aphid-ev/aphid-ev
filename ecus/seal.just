# Seals the applications that run behind the bootloader. Imported by the
# justfiles under ecus/ that build one.

# Fill in the image header of a linked application ELF, and write the raw image
# for flashing over CAN next to it with `.bin`. The tool is a host workspace
# member, so it runs from the repository root: run from a firmware's directory,
# the cargo config there would build it for the MCU.
[working-directory('../..')]
_seal elf:
    cargo run --quiet -p boot-image -- "{{ elf }}"
