ENTRY(pipeline_entry)
MEMORY {
  FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 256K
  SRAM (rw) : ORIGIN = 0x20000000, LENGTH = 48K
}
SECTIONS {
  .text : { *(.text.pipeline_entry) *(.text .text.*) } > FLASH
  .rodata : { *(.rodata .rodata.*) } > FLASH
  .bss (NOLOAD) : { *(.bss .bss.*) } > SRAM
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) }
}
