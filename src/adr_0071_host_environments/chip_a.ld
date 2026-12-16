ENTRY(_start)
MEMORY {
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 128K
    RAM (rw) : ORIGIN = 0x20000000, LENGTH = 32K
}
_stack_top = ORIGIN(RAM) + LENGTH(RAM);
SECTIONS {
    /* Keep symbols and stack sizes for image verification. */
    /DISCARD/ : { *(.debug*) }
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .ARM.exidx : { *(.ARM.exidx*) } > FLASH
    .data : { _data_start = .; *(.data*) _data_end = .; } > RAM AT> FLASH
    .bss (NOLOAD) : { _bss_start = .; *(.bss*) *(COMMON) _bss_end = .; } > RAM
    _data_load = LOADADDR(.data);
    ASSERT(_bss_end <= _stack_top - 8K, "less than 8 KiB left for stack")
}
