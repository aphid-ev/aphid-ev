/* STM32G431CB, behind the bootloader. */
MEMORY
{
    FLASH : ORIGIN = 0x08002000, LENGTH = 120K
    RAM : ORIGIN = 0x20000000, LENGTH = 32K
}

INCLUDE image_header.x
