/* STM32G491RE, behind the bootloader. */
MEMORY
{
    FLASH : ORIGIN = 0x08002000, LENGTH = 504K
    RAM : ORIGIN = 0x20000000, LENGTH = 112K
}

INCLUDE image_header.x
