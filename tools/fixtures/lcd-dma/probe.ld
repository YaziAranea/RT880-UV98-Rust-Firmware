ENTRY(probe_entry)
MEMORY {
  FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 256K
  SRAM (rw) : ORIGIN = 0x20000000, LENGTH = 48K
}
SECTIONS {
  .text : { *(.text.probe_entry) *(.text .text.*) } > FLASH
  .rodata : { *(.rodata .rodata.*) } > FLASH
  .probe_pixels : { KEEP(*(.probe_pixels)) } > SRAM AT> FLASH
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) }
}
