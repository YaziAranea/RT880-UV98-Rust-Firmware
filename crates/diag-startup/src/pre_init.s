/* AT32F423 diagnostic pre-init. Called by cortex-m-rt Reset before RAM init.
 * r0-r3/r12 only, no stack/RAM/BL/Rust. Tail UART helper preserves LR.
 * See research/diag-startup/EVIDENCE-RU.txt for limitations and invariants.
 */
.syntax unified
.thumb

/* Entry: Inline macro taking an MMIO word address, clear mask and set mask.
 * Registers: r0 holds the address, r1 the sampled and modified word, r2 each mask in turn.
 *   r3, r12, LR and r4-r11 preserved.
 * Exit: Writes (old value AND NOT clear) OR set and falls through, retaining the address in
 *   r0 for possible readback.
 * Stack: No stack access.
 * Flags: APSR and PRIMASK unchanged.
 * Why: Change selected fields without replacing the entire register.
 */
.macro diag_modify address, clear, set
    diag_load r0, \address
    ldr r1, [r0]
    diag_load r2, \clear
    bic r1, r1, r2
    diag_load r2, \set
    orr r1, r1, r2
    str r1, [r0]
.endm

/* RF-off checks/bitbang. No stack, BL, RAM, or callee-saved register.
 * r12 carries the shared path tag. r3 shifts 24 RF bits plus a stop bit.
 * Startup runs at HICK8. The terminal path can precede clock normalization,
 * so use 1540 iterations there for at least 10 us at up to 154 MHz.
 * Actual pin timing/voltage and RF-chip acceptance remain unmeasured.
 */
/* Entry: Inline macro taking an absolute MMIO address, mask, expected masked value and
 *   rejection target.
 * Registers: r0 receives the address, r1 the readback and r2 the mask or expected value.
 *   r3, r12, LR and r4-r11 preserved.
 * Exit: Falls through if fields match; jumps to bad otherwise.
 * Stack: No stack access.
 * Flags: TST or CMP updates APSR condition flags. PRIMASK unchanged.
 * Why: Centralize a read-only guard using the same field check as other pin readbacks.
 */
.macro diag_rf_require address, mask, expected, bad=.Ldiag_terminal_report
    diag_load r0, \address
    diag_rf_require_field 0, \mask, \expected, \bad
.endm

/* Entry: r0 holds a register-block base. Assembler arguments supply offset, mask, expected
 *   masked value and rejection target.
 * Registers: r1 holds readback and for nonzero expected also the masked value. r2 holds the
 *   mask and then nonzero expected. r0, r3, r12, LR and r4-r11 preserved.
 * Exit: Falls through when the masked bits match. Mismatch branches to bad.
 * Stack: No stack access.
 * Flags: TST or CMP updates APSR condition flags. PRIMASK unchanged.
 * Why: Check several registers through one base. A zero reference can use TST directly.
 */
.macro diag_rf_require_field offset, mask, expected, bad
    ldr r1, [r0, #\offset]
    diag_load r2, \mask
.if \expected == 0
    tst r1, r2
.else
    and r1, r1, r2
    diag_load r2, \expected
    cmp r1, r2
.endif
    bne.w \bad
.endm

/* Entry: Inline GPIO lock check for a port and pin mask, with a failure branch.
 * Registers: r0 is the GPIO base, r1 is LCKR, r2 is scratch for the selected pins. r3, r12,
 *   LR and r4-r11 preserved.
 * Exit: Falls through when the lock key is inactive or no selected pin is locked. Otherwise
 *   branches to bad.
 * Stack: No stack access.
 * Flags: TST updates APSR flags. PRIMASK unchanged.
 * Why: Exclude locked pins before trying to claim the GPIOs.
 */
.macro diag_rf_unlocked port, mask, bad=.Ldiag_terminal_report
    diag_load r0, \port
    ldr r1, [r0, #0x1c]
    tst r1, #0x10000
    beq .Lrf_unlocked\@
    diag_load r2, \mask
    tst r1, r2
    bne.w \bad
.Lrf_unlocked\@:
.endm

/* Entry: Inline check. Assembler arguments identify the port, mask of selected pins, expected
 *   latch bits, mask of their two-bit fields, mode, drive and failure target.
 * Registers: r0 holds the GPIO base. r1 and r2 hold readback and compare operands. r3, r12,
 *   LR and r4-r11 preserved.
 * Exit: Checks output latch, mode, push-pull type, drive and no-pull fields. Any mismatch
 *   branches to bad.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Validate configuration readback before serial requests. This does not sample
 *   external voltage or read an RF-chip response.
 */
.macro diag_rf_output_present port, mask, high, fields, mode, drive, bad=.Ldiag_terminal_report
    diag_load r0, \port
    diag_rf_require_field 0x14, \mask, \high, \bad
    diag_rf_require_field 0, \fields, \mode, \bad
    diag_rf_require_field 4, \mask, 0, \bad
    diag_rf_require_field 8, \fields, \drive, \bad
    diag_rf_require_field 12, \fields, 0, \bad
.endm

/* Entry: Inline wait. r12 bit 0 selects terminal timing when set and HICK8 timing when
 *   clear.
 * Registers: r2 counts down 500 or 1540 iterations to zero. r0, r1, r3, r12, LR and r4-r11
 *   preserved.
 * Exit: Falls through after the countdown.
 * Stack: No stack access.
 * Flags: TST and SUBS update APSR. PRIMASK unchanged.
 * Why: Provide a minimum wait in core cycles for the two call paths, including when the
 *   terminal clock has yet to be normalized.
 */
.macro diag_rf_phase
    movw r2, #500
    tst.w r12, #1
    it ne
    movwne r2, #1540
.Lrf_delay\@:
    subs r2, #1
    bne .Lrf_delay\@
.endm

.pushsection .rodata.diag_rf_frames, "a", %progbits
.balign 4
.Ldiag_rf_frames:
    /* Encoded words for registers 33, 36, 30 and 37 in wire order. */
    .word 0x33000080, 0x36007f80, 0x30000080, 0x371d0080
.popsection

/* Entry: Inline request writer after pin guards. Assembler supplies CS and SCK bases and
 *   pin masks and the GPIOC data mask. r12 starts with path bits 1:0 only.
 * Registers: r0 addresses the table or GPIO, r1 holds byte offset or pin mask, r2 is delay
 *   budget, r3 shifts the current word. r12 bits 3:2 index table words. LR and r4-r11
 *   preserved.
 * Exit: For each table word, asserts CS, shifts 24 bits using APSR carry, releases CS, then
 *   advances. A sentinel bit ends each word; bit 4 terminates the table and is cleared,
 *   leaving the original path bits.
 * Stack: No stack access. The request table is read from Flash.
 * Flags: LSLS sets carry for the bit branch. Delay loops and comparisons update NZCV.
 *   PRIMASK unchanged.
 * Why: Use a sentinel for the bit count and keep the table index beside the path bits while
 *   the delay reuses r2.
 */
.macro diag_rf_write_off_frames cs_port, cs_pin, sck_port, sck_pin, data_pin
.Lrf_frame\@:
    movw r0, #:lower16:.Ldiag_rf_frames
    movt r0, #:upper16:.Ldiag_rf_frames
    /* Bits 2-3 of r12 hold the table offset; bits 0-1 hold the path tag. */
    bic.w r1, r12, #3
    ldr r3, [r0, r1]
    /* SCK low before selecting, then address/high/low bytes MSB-first. */
    diag_load r0, \sck_port
    movw r1, #\sck_pin
    str r1, [r0, #0x28]
    diag_load r0, \cs_port
    movw r1, #\cs_pin
    str r1, [r0, #0x28]
.Lrf_bit\@:
    diag_load r0, \sck_port
    movw r1, #\sck_pin
    str r1, [r0, #0x28]
    diag_load r0, 0x40020800
    movw r1, #\data_pin
    lsls r3, r3, #1
    bcc .Lrf_zero\@
    str r1, [r0, #0x18]
    b .Lrf_setup\@
.Lrf_zero\@:
    str r1, [r0, #0x28]
.Lrf_setup\@:
    diag_rf_phase
    diag_load r0, \sck_port
    movw r1, #\sck_pin
    str r1, [r0, #0x18]
    diag_rf_phase
    /* The stop bit reaches bit 31 just after the 24th data bit. */
    cmp.w r3, #0x80000000
    bne .Lrf_bit\@
    diag_load r0, \cs_port
    movw r1, #\cs_pin
    str r1, [r0, #0x18]
    diag_rf_phase
    add.w r12, r12, #4
    tst.w r12, #16
    beq .Lrf_frame\@
    bic.w r12, r12, #16
.endm

/* Physically exercised by UART observer 0.1.2 on PID 0x700a3246. These
 * bounded operations precede identity rejection so the rejection is visible.
 * No data RAM/stack or callee-saved register is used, including on timeout.
 */
/* Entry: Inline poll. Assembler supplies an MMIO address, mask, expected masked value and
 *   timeout branch.
 * Registers: r0 holds the address, r1 the masked readback, r2 the mask or comparison value,
 *   r3 the remaining retry budget. r12, LR and r4-r11 preserved.
 * Exit: Falls through on match. Jumps to bad after 100000 mismatches.
 * Stack: No stack access.
 * Flags: CMP and SUBS update APSR. PRIMASK unchanged.
 * Why: Bound each clock readback wait independently so a peripheral fault can lead to the
 *   failure path.
 */
.macro diag_poll address, mask, expected, bad
    diag_load r0, \address
    diag_load r3, 100000
.Lpoll\@:
    ldr r1, [r0]
    diag_load r2, \mask
    and r1, r1, r2
    diag_load r2, \expected
    cmp r1, r2
    beq .Lpolled\@
    subs r3, #1
    bne .Lpoll\@
    b.w \bad
.Lpolled\@:
.endm

/* Entry: Inline delay/barriers after a clock-divider change. No register operands.
 * Registers: All general-purpose registers and LR preserved.
 * Exit: Falls through after 40 NOPs, then DSB and ISB.
 * Stack: No stack access.
 * Flags: APSR and PRIMASK unchanged.
 * Why: Allow settling time, complete prior accesses and synchronize following instructions.
 */
.macro diag_settle
    .rept 40
        nop
    .endr
    dsb
    isb
.endm

/* Entry: Inline clock normalization on the supported CRM mapping. Assembler supplies the
 *   failure continuation.
 * Registers: r0 addresses CRM registers, r1 holds modified words or readback, r2 masks or
 *   comparison values, r3 poll budget. r12 path tag, LR and r4-r11 preserved.
 * Exit: Slows direct HICK before switching to it, then removes the selected divisors and
 *   validates final fields. Any poll timeout branches to bad with partial configuration
 *   possible.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Use direct HICK8 and known AHB/APB2 settings without relying on the inherited PLL
 *   for UART timing.
 */
.macro diag_hick8_bootstrap bad
    /* Preserve PLL/HEXT configuration, HICKDIV bit12, APB1 divider and all
     * Flash/PWC/WDT state. Slow direct HICK before switching away from PLL. */
    diag_modify 0x400238a4, 0x30, 0x30
    diag_modify 0x40023800, 0, 1
    diag_poll 0x40023800, 2, 2, \bad
    diag_modify 0x400238a4, 0x00070000, 0x00040000
    diag_settle
    diag_modify 0x400238a0, 0x00004000, 0
    diag_modify 0x40023808, 3, 0
    diag_poll 0x40023808, 12, 0, \bad
    diag_modify 0x40023808, 0x0000e0f0, 0
    diag_modify 0x400238a4, 0x00070000, 0
    diag_settle
    diag_modify 0x400238a4, 0x30, 0
    diag_poll 0x40023800, 3, 3, \bad
    diag_poll 0x40023808, 0x0000e0ff, 0, \bad
    diag_poll 0x400238a0, 0x00004000, 0, \bad
    diag_poll 0x400238a4, 0x00070030, 0, \bad
.endm

.pushsection .rodata.diag_gpio_lock, "a", %progbits
.balign 4
.Ldiag_gpio_lock_descriptors:
.popsection
.set .Ldiag_gpio_lock_index, 0

/* mode_mask: two bits per owned pin; mode_bits: output 01 per pin.
 * drive_bits: moderate drive 10 per pin. drain: 0 or owned pin mask.
 * Latch is preloaded before the output mode is exposed. No whole-port reset.
 */
/* Entry: Inline GPIO setup. Port and masks describe owned pins, initial latch values and
 *   mode, drive and drain fields. terminal chooses the lock-failure ABI at assembly time.
 * Registers: r0 holds the port and becomes the lock descriptor index on a nonterminal lock
 *   failure. r1 holds readback or the new word; r2 is the mask or type; r3 is the drive or
 *   mode pattern. r12, LR and r4-r11 preserved.
 * Exit: Locked requested pins branch before writes. The nonterminal path passes an index to
 *   .Ldiag_gpio_lock_fail; the terminal-style path jumps to bad. Success preloads the latch
 *   and then applies type, pulls, drive and mode.
 * Stack: No stack access. Lock descriptors are emitted to Flash by the assembler.
 * Flags: TST updates APSR condition flags; a nonterminal rejection also executes MOVS.
 *   PRIMASK unchanged.
 * Why: Preloading the latch sets the intended level before the pin becomes an output.
 */
.macro diag_output port, low, high, mask, mode_mask, mode_bits, drive_bits, drain, terminal=0, bad=.Ldiag_terminal_report
    diag_load r0, \port
    ldr r1, [r0, #0x1c]
    tst r1, #0x10000
    beq .Lunlocked\@
    diag_load r2, \mask
    tst r1, r2
    beq .Lunlocked\@
.if \terminal == 0
    /* Emit the exact arguments at the lock check, outside the code section. */
    .pushsection .rodata.diag_gpio_lock, "a", %progbits
    .word \port, \mask
    .popsection
    .if .Ldiag_gpio_lock_index > 15
        .error "GPIO lock descriptor index exceeds the fault tag"
    .endif
    movs r0, #.Ldiag_gpio_lock_index
    .set .Ldiag_gpio_lock_index, .Ldiag_gpio_lock_index + 1
    b.w .Ldiag_gpio_lock_fail
.else
    b.w \bad
.endif
.Lunlocked\@:
.if \low != 0
    diag_load r1, \low
    str r1, [r0, #0x28]
.endif
.if \high != 0
    diag_load r1, \high
    str r1, [r0, #0x18]
.endif
    ldr r1, [r0, #4]
    diag_load r2, \mask
    bic r1, r1, r2
    diag_load r2, \drain
    orr r1, r1, r2
    str r1, [r0, #4]
    diag_load r2, \mode_mask
    ldr r1, [r0, #12]
    bic r1, r1, r2
    str r1, [r0, #12]
    ldr r1, [r0, #8]
    bic r1, r1, r2
    diag_load r3, \drive_bits
    orr r1, r1, r3
    str r1, [r0, #8]
    ldr r1, [r0]
    bic r1, r1, r2
    diag_load r3, \mode_bits
    orr r1, r1, r3
    str r1, [r0]
.endm

/* Entry: Inline guarded RF-A shutdown request. Caller has checked identity and GPIO clocks,
 *   supplied rejection target and prepared r12 path bits.
 * Registers: r0 is the GPIO/table base, r1 the data or mask, r2 the compare operand or
 *   delay count, r3 the configuration constant or shift word. r12 table index is temporary;
 *   path bits, LR and r4-r11 preserved.
 * Exit: Requests low MCU gate levels, checks readback and serial locks, configures serial
 *   pins and sends the off table. A failed guard jumps to bad; prior GPIO writes can
 *   remain.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Establish MCU-side prerequisites before sending RF-A requests. Completion is not
 *   RF-chip feedback.
 */
.macro diag_rf_a_off bad
    diag_output 0x40020800, 0x8030, 0, 0x8030, 0xc0000f00, 0x40000500, 0x80000a00, 0, 1, \bad
    diag_output 0x40020400, 0x0800, 0, 0x0800, 0x00c00000, 0x00400000, 0x00800000, 0, 1, \bad
    diag_output 0x40021400, 0x0100, 0, 0x0100, 0x00030000, 0x00010000, 0x00020000, 0, 1, \bad
    diag_output 0x40020000, 0x0010, 0, 0x0010, 0x00000300, 0x00000100, 0x00000200, 0, 1, \bad
    dsb
    isb
    /* MCU gate LOW precedes every RF-A pulse. Reject register readback faults
     * and all RF-A pin locks before taking ownership of any serial pin. */
    diag_rf_output_present 0x40020800, 0x8030, 0, 0xc0000f00, 0x40000500, 0x80000a00, \bad
    diag_rf_output_present 0x40020400, 0x0800, 0, 0x00c00000, 0x00400000, 0x00800000, \bad
    diag_rf_output_present 0x40021400, 0x0100, 0, 0x00030000, 0x00010000, 0x00020000, \bad
    diag_rf_output_present 0x40020000, 0x0010, 0, 0x00000300, 0x00000100, 0x00000200, \bad
    diag_rf_unlocked 0x40020000, 0x0100, \bad
    diag_rf_unlocked 0x40021400, 0x0040, \bad
    diag_rf_unlocked 0x40020800, 0x0200, \bad
    diag_output 0x40020000, 0, 0x0100, 0x0100, 0x00030000, 0x00010000, 0x00020000, 0, 1, \bad
    diag_output 0x40021400, 0x0040, 0, 0x0040, 0x00003000, 0x00001000, 0x00002000, 0, 1, \bad
    diag_output 0x40020800, 0x0200, 0, 0x0200, 0x000c0000, 0x00040000, 0x00080000, 0, 1, \bad
    dsb
    diag_rf_output_present 0x40020000, 0x0100, 0x0100, 0x00030000, 0x00010000, 0x00020000, \bad
    diag_rf_output_present 0x40021400, 0x0040, 0, 0x00003000, 0x00001000, 0x00002000, \bad
    diag_rf_output_present 0x40020800, 0x0200, 0, 0x000c0000, 0x00040000, 0x00080000, \bad
    /* BK4802A register33 includes V/U PA bits3/2; MCU gates alone cannot
     * disable them. These are write requests, not RF readback or RF-off proof. */
    diag_rf_write_off_frames 0x40020000, 0x100, 0x40021400, 0x40, 0x200
    dsb
.endm


/* Entry: Inline guarded RF-B shutdown request. Caller has checked identity and GPIO clocks;
 *   supply r12 path bits and rejection target.
 * Registers: r0 is the GPIO/table base, r1 the data or mask, r2 the compare operand or
 *   delay count, r3 the configuration constant or shift word. r12 table index is temporary;
 *   path bits, LR and r4-r11 preserved.
 * Exit: Requires the shared low outputs, claims the serial pins, sends off requests and
 *   checks final GPIO fields. Any failed guard jumps to bad; prior GPIO writes can remain.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Allow an independent B attempt after A without assuming A's bus transaction
 *   succeeded.
 */
.macro diag_rf_b_off bad
    diag_rf_output_present 0x40020800, 0x8030, 0, 0xc0000f00, 0x40000500, 0x80000a00, \bad
    diag_rf_output_present 0x40020400, 0x0800, 0, 0x00c00000, 0x00400000, 0x00800000, \bad
    diag_rf_output_present 0x40021400, 0x0100, 0, 0x00030000, 0x00010000, 0x00020000, \bad
    diag_rf_output_present 0x40020000, 0x0010, 0, 0x00000300, 0x00000100, 0x00000200, \bad
    diag_rf_unlocked 0x40020800, 0x01c0, \bad
    diag_output 0x40020800, 0, 0x0080, 0x0080, 0x0000c000, 0x00004000, 0x00008000, 0, 1, \bad
    diag_output 0x40020800, 0x0140, 0, 0x0140, 0x00033000, 0x00011000, 0x00022000, 0, 1, \bad
    dsb
    diag_rf_output_present 0x40020800, 0x01c0, 0x0080, 0x0003f000, 0x00015000, 0x0002a000, \bad
    diag_rf_write_off_frames 0x40020800, 0x80, 0x40020800, 0x100, 0x40
    dsb
    diag_rf_output_present 0x40020800, 0x01c0, 0x0180, 0x0003f000, 0x00015000, 0x0002a000, \bad
.endm

.section .text.__pre_init, "ax", %progbits
/* The stackless UART continuation uses ADR.W with a word-aligned PC. */
.p2align 2
.global __pre_init
.type __pre_init, %function
.thumb_func
/* Entry: cortex-m-rt Reset calls via BL before RAM initialization. No argument registers.
 *   LR holds the Reset continuation. Requires the privileged Cortex-M4/AT32 register map
 *   for the initial bootstrap.
 * Registers: r0-r3 are MMIO, compare and UART scratch; r12 carries branch selectors and
 *   UART state. LR and r4-r11 are preserved along the return path.
 * Exit: Quiesces core interrupts and bus masters, normalizes HICK, performs guarded RF
 *   requests and verifies startup assumptions. BX LR on success. Rejection enters the
 *   fail-stop loop, with diagnostics where possible.
 * Stack: No stack or writable RAM access. Boot diagnostics can read MSP as a special
 *   register.
 * Flags: APSR condition flags are scratch. CPSID i sets PRIMASK and success returns with it
 *   still set.
 * Why: Do the mandatory fixed-map boot work before RAM initialization while keeping
 *   the Reset return address live.
 */
__pre_init:
    mov.w r12, #0
    cpsid i
    /* Entry: Initial interrupt and vector phase with PRIMASK already set.
     * Registers: r0/r1 are NVIC pointers or core-MMIO address/data, r2 is the all-ones NVIC
     *   mask or modify scratch, r3 counts eight banks. r12, LR and r4-r11 preserved.
     * Exit: Stops SysTick, disables and clears eight external IRQ banks, clears pending
     *   PendSV/SysTick, sets VTOR and clears selected sleep bits.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: Remove inherited interrupt state before any clock switch. The later detailed
     *   pass additionally checks ICTR.
     */
    /* The working 0.1.2 observer establishes this fixed Cortex-M4/F423
     * bootstrap contract. Do not let an identity/context rejection hide it.
     * Runtime Reset called us with BL; preserve LR and r4-r11 unchanged. */
    diag_load r0, 0xe000e010
    movs r1, #0
    str r1, [r0]
    str r1, [r0, #4]
    str r1, [r0, #8]
    diag_load r0, 0xe000e180
    diag_load r1, 0xe000e280
    mvn r2, #0
    movs r3, #8
.Ldiag_early_irq_bank:
    str r2, [r0], #4
    str r2, [r1], #4
    subs r3, #1
    bne .Ldiag_early_irq_bank
    diag_load r0, 0xe000ed04
    diag_load r1, 0x0a000000
    str r1, [r0]
    diag_load r1, 0x08002800
    str r1, [r0, #4]
    diag_modify 0xe000ed10, 6, 0
    /* Entry: Inherited bus quiesce after core IRQ setup. r12 is still the startup selector.
     * Registers: r0-r2 carry register addresses, data and masks. r3, r12, LR and r4-r11
     *   preserved.
     * Exit: Gates DMA/OTG and SPI2/3, asserts resets, synchronizes and branches to the
     *   shared clock normalizer.
     * Stack: No stack access.
     * Flags: APSR unchanged by this phase. PRIMASK remains set.
     * Why: Stop inherited peripheral activity before switching clocks or exposing TX on
     *   PA11.
     */
    /* Stop bus masters before UART ownership or clock changes. SPI2/3 are
     * gated and held reset; external CS and RF controls await exact guards. */
    diag_modify 0x40023830, 0x01400000, 0
    diag_modify 0x40023834, 0x00000080, 0
    diag_modify 0x40023810, 0, 0x01400000
    diag_modify 0x40023814, 0, 0x00000080
    diag_modify 0x40023840, 0x0000c000, 0
    diag_modify 0x40023820, 0, 0x0000c000
    dsb
    isb
    b.w __diag_hick8_shared
/* Entry: B continuation after successful HICK8 normalization. r12 still carries the startup
 *   selector.
 * Registers: r0 reads IPSR/CONTROL or holds an MMIO address; r1 holds readback, r2 compare
 *   constant. The admissible path clears r12 before handing off. LR and r4-r11 preserved.
 * Exit: Early context, identity, IRQ or LEXT mismatch skips RF work and proceeds to the
 *   reporting/diagnostic pass. GPIO clock readback failure goes to early RF failure.
 *   Otherwise branches to the shared RF request path.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK remains set.
 * Why: Reject unexpected inputs before any RF pin request, while letting the later checks
 *   identify the rejection.
 */
.Ldiag_startup_hick_ready:
    /* A watchdog resets the MCU, not necessarily the RF chip. Before ANY UART
     * byte, make the same guarded shutdown attempt at normalized HICK8. The
     * original detailed guards below still diagnose every rejected profile.
     * Early rejection skips pins/frames, then continues to bounded logging. */
    /* Entry: Inline CPU context check. On the early pass it precedes RF pin work; on the
     *   detailed pass it follows bootstrap telemetry.
     * Registers: r0 reads IPSR then CONTROL. r1-r12 and LR preserved during the check.
     * Exit: Continues only when IPSR is zero and CONTROL bits 1:0 are clear (privileged
     *   Thread mode using MSP). Otherwise takes this pass's RF skip or context failure
     *   branch.
     * Stack: No stack access. CONTROL selects the active stack in Thread mode.
     * Flags: CMP and TST set APSR condition flags. PRIMASK remains set.
     * Why: Verify runtime context before GPIO ownership or returning into Reset.
     */
    mrs r0, IPSR
    cmp r0, #0
    bne.w .Ldiag_early_rf_done
    mrs r0, CONTROL
    tst r0, #3
    bne.w .Ldiag_early_rf_done
    diag_rf_require 0xe0042020, 0xff00, 0x1200, .Ldiag_early_rf_done
    diag_load r0, 0xe0042000
    ldr r1, [r0]
    diag_load r2, 0x700a3243
    cmp r1, r2
    beq .Ldiag_early_rf_pid_ok
    diag_load r2, 0x700a3246
    cmp r1, r2
    bne.w .Ldiag_early_rf_done
.Ldiag_early_rf_pid_ok:
    diag_rf_require 0xe0042020, 0xff07, 0x1200, .Ldiag_early_rf_done
    diag_load r0, 0x1ffff7e0
    ldrh r1, [r0]
    cmp r1, #256
    bne.w .Ldiag_early_rf_done
    diag_load r0, 0xe000e004
    ldr r1, [r0]
    and r1, r1, #15
    cmp r1, #7
    bhi.w .Ldiag_early_rf_done
    diag_rf_require 0x40023870, 1, 0, .Ldiag_early_rf_done
    diag_modify 0x40023830, 0, 0x27
    diag_rf_require 0x40023830, 0x27, 0x27, .Ldiag_early_rf_failure
    dsb
    mov.w r12, #0
    b.w __diag_rf_off_shared
/* Entry: Startup failure continuation reached after GPIO clock readback or either RF
 *   request path guard failed.
 * Registers: r12 becomes selector zero for UART setup, then carries UART ready/sum. r0-r3
 *   are UART scratch. LR and r4-r11 preserved.
 * Exit: B to shared UART setup, then emit bootstrap and E100000A if available and enter
 *   fail-stop. No return to Reset.
 * Stack: No stack access.
 * Flags: APSR scratch in formatter; PRIMASK remains set.
 * Why: Retain a distinct startup failure path even if inherited GPIO fields appear
 *   acceptable.
 */
.Ldiag_early_rf_failure:
    /* A partially configured/guard-rejected off attempt must never proceed
     * into ordinary main, even if inherited pin fields happened to look good. */
    mov.w r12, #0
    b.w __diag_uart_init_shared
.Ldiag_early_rf_failure_uart:
    diag_frame 0x00000300, 0, 0x00000108, 0, 0, 0, 0
    diag_frame 0xe100000a, 1, 0x4002001c, 1, 0x4002081c, 1, 0x4002141c
    b.w .Ldiag_pre_init_fail
/* Entry: Startup continuation after a completed RF request path or an early guard skip.
 *   Detailed checks still follow.
 * Registers: r12 becomes selector one, then ready and formatter state. r0-r3 are UART
 *   scratch and later guard operands. LR and r4-r11 preserved.
 * Exit: Shared UART setup resumes at .Ldiag_early_rf_done_uart. It attempts initial frames
 *   and continues to detailed context and identity checks even if TX is unavailable.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK remains set.
 * Why: Separate optional telemetry from explicit accept/reject checks and keep the first
 *   clock values tied to normalized HICK.
 */
.Ldiag_early_rf_done:
    mov.w r12, #0x10000
    b.w __diag_uart_init_shared
.Ldiag_early_rf_done_uart:
    /* First frame is constant and follows the guarded RF-off attempt. */
    diag_frame 0x00000300, 0, 0x00000108, 0, 0, 0, 0
    diag_frame 0x00000301, 4, 0, 3, 0, 5, 0
    /* Clock values here are normalized, not entry snapshots. */
    diag_frame 0x00000302, 1, 0x40023800, 1, 0x40023808, 1, 0x40023804

    /* Entry: Inline CPU context check. On the early pass it precedes RF pin work; on the
     *   detailed pass it follows bootstrap telemetry.
     * Registers: r0 reads IPSR then CONTROL. r1-r12 and LR preserved during the check.
     * Exit: Continues only when IPSR is zero and CONTROL bits 1:0 are clear (privileged
     *   Thread mode using MSP). Otherwise takes this pass's RF skip or context failure
     *   branch.
     * Stack: No stack access. CONTROL selects the active stack in Thread mode.
     * Flags: CMP and TST set APSR condition flags. PRIMASK remains set.
     * Why: Verify runtime context before GPIO ownership or returning into Reset.
     */
    mrs r0, IPSR
    cmp r0, #0
    bne.w .Ldiag_context_fail
    mrs r0, CONTROL
    tst r0, #3
    bne.w .Ldiag_context_fail

    /* Family/revision/PID/flash remain exact guards for all RF pin requests. */
    diag_load r0, 0xe0042020
    ldr r1, [r0]
    and r1, r1, #0xff00
    cmp r1, #0x1200
    bne.w .Ldiag_family_fail
    diag_frame 0x00000001

    /* Exact permitted MCU variants; this does not identify the radio PCB. */
    diag_load r0, 0xe0042000
    ldr r1, [r0]
    diag_load r2, 0x700a3243
    cmp r1, r2
    beq .Ldiag_pid_ok
    diag_load r2, 0x700a3246
    cmp r1, r2
    bne.w .Ldiag_pid_fail
.Ldiag_pid_ok:
    ldr r1, [r0, #0x20]
    diag_load r2, 0xff07
    and r1, r1, r2
    movw r2, #0x1200
    cmp r1, r2
    bne.w .Ldiag_series_fail
    diag_load r0, 0x1ffff7e0
    ldrh r1, [r0]
    cmp r1, #256
    bne.w .Ldiag_flash_fail

    /* Capture guard inputs before they can reject. Watchdog observations are
     * read-only; the Rust startup keeps the inherited watchdog policy. */
    diag_frame 0x00000303, 1, 0x40023870, 1, 0xe000e004, 1, 0x40023830
    diag_frame 0x00000306, 1, 0x40003004, 1, 0x40003008, 1, 0x40002c00

    /* Entry: Detailed interrupt/vector pass after context and MCU identity checks.
     * Registers: r0 addresses core MMIO and then counts banks from ICTR; r1 is store data,
     *   r2/r3 advance disable and clear pointers. r12, LR and r4-r11 preserved.
     * Exit: Stops SysTick before reading ICTR. Rejects counts over eight banks.
     *   Otherwise clears interrupt enables and pending state, installs VTOR,
     *   updates sleep bits and synchronizes.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: The normalized interrupt state and explicit count check guard the eventual
     *   return to runtime Reset.
     */
    /* Stop SysTick, disable/clear external IRQ banks, clear PendSV/SysTick. */
    diag_load r0, 0xe000e010
    movs r1, #0
    str r1, [r0]
    str r1, [r0, #4]
    str r1, [r0, #8]
    diag_load r0, 0xe000e004
    ldr r0, [r0]
    and r0, r0, #15
    adds r0, #1
    cmp r0, #8
    bhi.w .Ldiag_irq_fail
    diag_load r2, 0xe000e180
    diag_load r3, 0xe000e280
    mov.w r1, #0xffffffff
.Ldiag_irq_bank:
    str r1, [r2], #4
    str r1, [r3], #4
    subs r0, #1
    bne .Ldiag_irq_bank
    diag_load r0, 0xe000ed04
    mov.w r1, #0x0a000000
    str r1, [r0]
    diag_load r1, 0x08002800
    str r1, [r0, #4]
    diag_modify 0xe000ed10, 6, 0
    dsb
    isb

    /* Stop independent bus masters without enabling inherited channels. */
    diag_modify 0x40023830, 0x01400000, 0
    diag_modify 0x40023834, 0x00000080, 0
    diag_modify 0x40023810, 0, 0x01400000
    diag_modify 0x40023814, 0, 0x00000080
    dsb

    /* Entry: Startup GPIO-clock and oscillator guard phase after bus quiesce.
     * Registers: r0-r2 hold clock register addresses, readback and masks. r0-r3 and r12
     *   become frame scratch during lock/watchdog reporting. LR and r4-r11 preserved.
     * Exit: Verifies A/B/C/F clocks and emits available readbacks. A mismatch goes to GPIO
     *   failure; active LEXT goes to its rejection path. Otherwise continues to GPIO setup.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: Read required lock state without claiming pins, then exclude oscillator
     *   ownership before the GPIO writes.
     */
    /* Enable GPIO register clocks to read lock state before the LEXT gate.
     * Enabling these clocks alone does not claim a pin or change a latch. */
    diag_modify 0x40023830, 0, 0x27
    ldr r1, [r0]
    and r1, r1, #0x27
    cmp r1, #0x27
    bne.w .Ldiag_gpio_fail
    dsb
    diag_frame 0x00000304, 1, 0x4002001c, 1, 0x4002041c, 1, 0x4002081c
    diag_frame 0x00000305, 1, 0x4002141c, 1, 0x4000300c, 1, 0x40003010
    /* LEXT owns PC14/15. Reject instead of modifying backup domain state. */
    diag_load r0, 0x40023870
    ldr r1, [r0]
    tst r1, #1
    bne.w .Ldiag_lext_fail

    /* Entry: Final startup GPIO phase. Requires the detailed context, identity, IRQ and
     *   LEXT checks and verified GPIO clocks. r12 holds UART state.
     * Registers: r0-r3 serve configuration, readback and UART macros. r12 is used by frame
     *   output; LR and r4-r11 preserved.
     * Exit: Sets the specified inactive outputs/released columns, reasserts SPI resets, and
     *   verifies RF-A locks and MCU-side fields. Failure goes to a lock or RF-off report;
     *   success attempts a stage 3 report and returns via LR.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set on return.
     * Why: Leave defined GPIO and SPI ownership for runtime and catch a skipped or rejected
     *   early RF-A setup.
     */
    /* Related-board off/mute requests; PF0 antenna relay is untouched. */
    diag_output 0x40020800, 0x8030, 0, 0x8030, 0xc0000f00, 0x40000500, 0x80000a00, 0
    diag_output 0x40020400, 0x0800, 0, 0x0800, 0x00c00000, 0x00400000, 0x00800000, 0
    diag_output 0x40021400, 0x0100, 0, 0x0100, 0x00030000, 0x00010000, 0x00020000, 0
    diag_output 0x40020000, 0x0010, 0, 0x0010, 0x00000300, 0x00000100, 0x00000200, 0
    diag_frame 0x00000002
    /* RF-A CS + LCD CS, NOR CS, RF-B CS + LCD reset HIGH. */
    diag_output 0x40020000, 0, 0x8100, 0x8100, 0xc0030000, 0x40010000, 0x80020000, 0
    diag_output 0x40020400, 0, 0x1000, 0x1000, 0x03000000, 0x01000000, 0x02000000, 0
    diag_output 0x40020800, 0, 0x4080, 0x4080, 0x3000c000, 0x10004000, 0x20008000, 0
    /* Keyboard columns PB0/1/2/10 released as open-drain HIGH. */
    diag_output 0x40020400, 0, 0x0407, 0x0407, 0x0030003f, 0x00100015, 0x0020002a, 0x0407
    dsb

    /* Reassert SPI2/SPI3 reset after CS requests; first abort preceded clocks. */
    diag_modify 0x40023840, 0x0000c000, 0
    diag_modify 0x40023820, 0, 0x0000c000
    dsb
    isb
    /* A rejected early RF-A pin takeover must never silently return success.
     * These exact final fields can only remain after the guarded off frames;
     * the ordinary GPIO setup above does not initialize PF6 or PC9. */
    diag_rf_unlocked 0x40020000, 0x0100, .Ldiag_rf_off_fail
    diag_rf_unlocked 0x40021400, 0x0040, .Ldiag_rf_off_fail
    diag_rf_unlocked 0x40020800, 0x0200, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40020000, 0x0100, 0x0100, 0x00030000, 0x00010000, 0x00020000, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40021400, 0x0040, 0x0040, 0x00003000, 0x00001000, 0x00002000, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40020800, 0x0200, 0, 0x000c0000, 0x00040000, 0x00080000, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40020800, 0x8030, 0, 0xc0000f00, 0x40000500, 0x80000a00, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40020400, 0x0800, 0, 0x00c00000, 0x00400000, 0x00800000, .Ldiag_rf_off_fail
    diag_rf_output_present 0x40021400, 0x0100, 0, 0x00030000, 0x00010000, 0x00020000, .Ldiag_rf_off_fail
    diag_frame 0x00000003
    bx lr

/* Entry: Detailed startup checks branch to these labels on guard failure. r12 still
 *   contains UART readiness.
 * Registers: r0 is set to a failure nibble for the tagged default descriptor; r0-r3 and r12
 *   become formatter scratch. LR and r4-r11 preserved.
 * Exit: Default cases attempt to report E1000000 plus the nibble. GPIO lock, CPU
 *   context and family labels use dedicated descriptors. All branch to fail-stop.
 * Stack: No stack access.
 * Flags: MOVS and frame code can change APSR condition flags. PRIMASK remains set.
 * Why: Keep the rejection cause in a bounded register-only report.
 */
.Ldiag_pid_fail:
    movs r0, #1
    b .Ldiag_default_fail_frame
.Ldiag_flash_fail:
    movs r0, #2
    b .Ldiag_default_fail_frame
.Ldiag_irq_fail:
    movs r0, #3
    b .Ldiag_default_fail_frame
.Ldiag_lext_fail:
    movs r0, #4
    b .Ldiag_default_fail_frame
.Ldiag_gpio_fail:
    movs r0, #5
    b .Ldiag_default_fail_frame
.Ldiag_series_fail:
    movs r0, #7
    b .Ldiag_default_fail_frame
.Ldiag_rf_off_fail:
    movs r0, #10
.Ldiag_default_fail_frame:
    diag_frame 0xe1000000, code_kind=6, tagged=1
    b.w .Ldiag_pre_init_fail
.Ldiag_gpio_lock_fail:
    diag_frame 0xe1000006, ak=7, bk=8, ck=9, tagged=1
    b.w .Ldiag_pre_init_fail
.Ldiag_context_fail:
    diag_frame 0xe1000008, 4, 0, 3, 0, 5, 0
    b.w .Ldiag_pre_init_fail
.Ldiag_family_fail:
    diag_frame 0xe1000009, 1, 0xe0042020, 0, 0x1200, 0, 0xff00
    b.w .Ldiag_pre_init_fail

/* No Rust handler, watchdog reload, stack access or recovery is attempted.
 * Inherited watchdog can reset the chip; this loop does not promise RF-off.
 */
/* Entry: Terminal B target shared by startup and exception paths. No input registers or
 *   return continuation required.
 * Registers: General-purpose registers and LR are untouched by the loop.
 * Exit: Masks configurable interrupts and repeatedly waits. If WFI returns, loops back. An
 *   inherited watchdog can reset the MCU.
 * Stack: No explicit stack access by this loop. Hardware exception entry can stack a frame.
 * Flags: APSR unchanged. CPSID i sets PRIMASK.
 * Why: Stop the current execution path without relying on RAM, Rust or a working UART.
 */
.Ldiag_pre_init_fail:
    cpsid i
    wfi
    b .Ldiag_pre_init_fail
.size __pre_init, . - __pre_init
.ltorg

/* Also valid before RAM initialization, from HardFault/DefaultHandler/NMI.
 * No return: the GPIO owners have been abandoned. An unsupported memory map
 * can still fault on the identity reads; no general unknown-chip recovery.
 */
.section .text.__diag_terminal_fail_stop, "ax", %progbits
.p2align 2
.global __diag_terminal_fail_stop
.type __diag_terminal_fail_stop, %function
.thumb_func
/* Entry: No-return terminal entry from fault/default/NMI paths. Uses no incoming argument.
 *   Requires privileged access for the MMIO/bootstrap sequence.
 * Registers: r0 is a special-register/MMIO address or frame value, r1/r2 are comparisons
 *   and UART scratch, r3 is scratch for nested helpers, r12 carries the current path state.
 *   LR and r4-r11 are left intact by this assembly path.
 * Exit: Rejects an unexpected family directly to fail-stop. Other failed guards go to
 *   terminal reporting; valid guards enter shared RF shutdown first. All terminal
 *   continuations end in fail-stop.
 * Stack: No software stack access. An exception reaching this code can already have stacked
 *   a frame.
 * Flags: APSR condition flags are scratch. CPSID i sets PRIMASK; it stays set.
 * Why: If the map allows it, stop inherited bus masters and request safe GPIO/RF states
 *   before attempting telemetry.
 */
__diag_terminal_fail_stop:
    mov.w r12, #0
    cpsid i
    diag_load r0, 0xe0042020
    ldr r1, [r0]
    and r1, r1, #0xff00
    cmp r1, #0x1200
    bne.w .Ldiag_pre_init_fail
    diag_modify 0x40023830, 0x01400000, 0
    diag_modify 0x40023834, 0x00000080, 0
    diag_modify 0x40023810, 0, 0x01400000
    diag_modify 0x40023814, 0, 0x00000080
    dsb
    diag_load r0, 0xe0042000
    ldr r1, [r0]
    diag_load r2, 0x700a3243
    cmp r1, r2
    beq .Ldiag_terminal_pid_ok
    diag_load r2, 0x700a3246
    cmp r1, r2
    bne.w .Ldiag_terminal_report
.Ldiag_terminal_pid_ok:
    ldr r1, [r0, #0x20]
    diag_load r2, 0xff07
    and r1, r1, r2
    movw r2, #0x1200
    cmp r1, r2
    bne.w .Ldiag_terminal_report
    diag_load r0, 0x1ffff7e0
    ldrh r1, [r0]
    cmp r1, #256
    bne.w .Ldiag_terminal_report
    /* A fault may arrive before normal startup stopped inherited bus masters. */
    diag_modify 0x40023830, 0x01400000, 0
    diag_modify 0x40023834, 0x00000080, 0
    diag_modify 0x40023810, 0, 0x01400000
    diag_modify 0x40023814, 0, 0x00000080
    dsb
    diag_load r0, 0x40023870
    ldr r1, [r0]
    tst r1, #1
    bne.w .Ldiag_terminal_report
    diag_modify 0x40023830, 0, 0x27
    ldr r1, [r0]
    and r1, r1, #0x27
    cmp r1, #0x27
    bne.w .Ldiag_terminal_report
    dsb
    mov.w r12, #1
    b.w __diag_rf_off_shared
/* Entry: Terminal continuation after guards reject or shared RF work finishes. No incoming
 *   tag is needed.
 * Registers: r0-r3 hold clock/GPIO/UART scratch. r12 becomes terminal HICK selector 1 and
 *   then terminal UART selector 2 before frame state takes over. LR and r4-r11 preserved.
 * Exit: Holds SPI2/3 in reset, normalizes HICK and uses UART if available to report IPSR,
 *   CFSR and HFSR. Any clock normalization failure or completed reporting reaches
 *   fail-stop.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK remains set.
 * Why: Clock changes and logging follow the RF attempt and independent SPI quiesce.
 */
.Ldiag_terminal_report:
    mov.w r12, #0
    /* RF-low attempts precede terminal clock/UART work. Abandoned SPI must
     * not continue across the frequency change even if a pin guard failed. */
    diag_modify 0x40023840, 0x0000c000, 0
    diag_modify 0x40023820, 0, 0x0000c000
    dsb
    mov.w r12, #1
    b.w __diag_hick8_shared
.Ldiag_terminal_hick_ready:
    mov.w r12, #0x20000
    b.w __diag_uart_init_shared
.Ldiag_terminal_report_uart:
    diag_frame 0xe1ff0000, 3, 0, 1, 0xe000ed28, 1, 0xe000ed2c
    b.w .Ldiag_pre_init_fail
.size __diag_terminal_fail_stop, . - __diag_terminal_fail_stop
.ltorg

/* Both callers have passed their own identity, clock and GPIO-clock guards.
 * Keep LR intact. r12 bit 0 identifies the terminal path, bit 1 records a
 * rejected chip. Always attempt B after A, even when A failed a pin guard.
 * Each continuation clears the tag before using the UART macros. */
.section .text.__diag_rf_off_shared, "ax", %progbits
.p2align 2
.global __diag_rf_off_shared
.type __diag_rf_off_shared, %function
.thumb_func
/* Entry: Private B entry. Caller's identity and GPIO-clock guards passed. r12 bit 0 =
 *   terminal (1) or startup (0); bit 1 starts clear.
 * Registers: r0-r3 are GPIO/table/shift/timing scratch. r12 bit 1 records rejection and
 *   temporary table-index bits are cleared by the request writer. LR and r4-r11 preserved.
 * Exit: Always tries B after A. Terminal caller branches to its report regardless of bit 1.
 *   Startup branches to failure if bit 1 is set, or continues to detailed checks when
 *   clear.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Reuse the same guarded request sequence without spending LR or a stack slot on
 *   shared continuations.
 */
__diag_rf_off_shared:
    diag_rf_a_off .Ldiag_shared_a_failed
.Ldiag_shared_try_b:
    diag_rf_b_off .Ldiag_shared_b_failed
    b .Ldiag_shared_continue
.Ldiag_shared_a_failed:
    orr.w r12, r12, #2
    b.w .Ldiag_shared_try_b
.Ldiag_shared_b_failed:
    orr.w r12, r12, #2
.Ldiag_shared_continue:
    tst.w r12, #1
    bne.w .Ldiag_terminal_report
    tst.w r12, #2
    bne.w .Ldiag_early_rf_failure
    b.w .Ldiag_early_rf_done
.size __diag_rf_off_shared, . - __diag_rf_off_shared
.ltorg

/* r12[17:16] selects the path after UART initialization. Only the UART
 * ready bit is carried into the existing frame formatters. */
.section .text.__diag_uart_init_shared, "ax", %progbits
.p2align 2
.global __diag_uart_init_shared
.type __diag_uart_init_shared, %function
.thumb_func
/* Entry: Private B entry. r12 bits 17:16 select the continuation (0 startup RF failure, 1
 *   startup normal, 2 terminal). Ready and low half start clear.
 * Registers: r0-r3 are baud/GPIO/USART scratch. r0 holds the extracted selector; r12 keeps
 *   only the UART-ready result after the selector is cleared. LR and r4-r11 preserved.
 * Exit: Dispatches to the selected report path even if no UART is available. Any selector
 *   other than 1 or 2 takes the startup RF failure continuation.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Separate caller selection from readiness, so a missing UART cannot choose the boot
 *   outcome.
 */
__diag_uart_init_shared:
    diag_uart_init
    ubfx r0, r12, #16, #2
    bic.w r12, r12, #0x30000
    cmp r0, #1
    beq.w .Ldiag_early_rf_done_uart
    cmp r0, #2
    beq.w .Ldiag_terminal_report_uart
    b.w .Ldiag_early_rf_failure_uart
.size __diag_uart_init_shared, . - __diag_uart_init_shared
.ltorg

/* The same bounded clock normalization runs before UART in both paths.
 * The original LR is still intact; r12=1 identifies the terminal path. */
.section .text.__diag_hick8_shared, "ax", %progbits
.p2align 2
.global __diag_hick8_shared
.type __diag_hick8_shared, %function
.thumb_func
/* Entry: Private B entry. r12 bit 0 selects terminal (1) or startup (0). Callers already
 *   gated inherited SPI.
 * Registers: r0-r3 are clock addresses, readback, field masks and polling scratch. r12, LR
 *   and r4-r11 preserved.
 * Exit: Bootstrap timeout goes to fail-stop. Success branches to terminal or startup
 *   HICK-ready continuation according to bit 0.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged.
 * Why: Centralize bounded HICK normalization without creating a nested call frame.
 */
__diag_hick8_shared:
    diag_hick8_bootstrap .Ldiag_pre_init_fail
    tst.w r12, #1
    bne.w .Ldiag_terminal_hick_ready
    b.w .Ldiag_startup_hick_ready
.size __diag_hick8_shared, . - __diag_hick8_shared
.ltorg
.purgem diag_modify
.purgem diag_output
.purgem diag_poll
.purgem diag_settle
.purgem diag_hick8_bootstrap
.purgem diag_rf_require
.purgem diag_rf_require_field
.purgem diag_rf_unlocked
.purgem diag_rf_output_present
.purgem diag_rf_phase
.purgem diag_rf_write_off_frames
.purgem diag_rf_b_off
.purgem diag_rf_a_off
