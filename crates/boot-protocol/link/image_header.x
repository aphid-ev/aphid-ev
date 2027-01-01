/* The image header of an application behind the bootloader, at a fixed 0x200
   from the start of the image (boot_protocol::image::HEADER_OFFSET), right
   after the vector table. The bootloader looks for it there and the image tool
   seals it there. `boot_protocol::image_header!` fills the section.

   The memory.x of the application includes this file after its MEMORY block.
   FLASH there starts at the application offset, 0x08002000, and not at the
   start of flash: the first 8K belong to the bootloader. Keep it in sync with
   BOOTLOADER_SIZE in ecus/bootloader/src/main.rs.

   The section starts where the vector table ends and fills the space up to
   0x200 with 0xff, the value of erased flash. Left as a gap, the linker
   zero-fills it in the ELF segment while objcopy and flash tools that work
   by section leave it erased, and the CRC would depend on the tool that
   flashed the image. */
SECTIONS
{
    .image_header :
    {
        FILL(0xff);
        . = ALIGN(0x200);
        __image_header = .;
        KEEP(*(.image_header));
        __eimage_header = .;
    } > FLASH
} INSERT AFTER .vector_table;

/* cortex-m-rt starts .text right after the vector table unless told
   otherwise. Start it after the header instead. */
_stext = ORIGIN(FLASH) + 0x210;

ASSERT(ORIGIN(FLASH) == 0x08002000,
    "The application is not linked right after the bootloader.");
ASSERT(__image_header == ORIGIN(FLASH) + 0x200,
    "The vector table runs into the image header at 0x200.");
ASSERT(__eimage_header - __image_header == 16,
    "The image header is missing: call boot_protocol::image_header! in the application.");
