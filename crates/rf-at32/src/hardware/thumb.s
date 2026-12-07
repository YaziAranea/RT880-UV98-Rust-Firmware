.syntax unified
.thumb

// Related RT-880 AT32F423 A bus only: PC9 DATA, PF6 SCK. Rust owns PA8 CS,
// GPIO direction, fault cleanup and idle restoration. Write only atomic masks.
.equ GPIOC_LOW, 0x0800
.equ GPIOF_LOW, 0x1400
.equ GPIO_HIGH, 0x4002
.equ IDT, 0x10
.equ SCR, 0x18
.equ CLR, 0x28
.equ DATA, 1 << 9
.equ SCK, 1 << 6

/* Entry: Inline setup. No argument registers are consumed.
 * Registers: r2 becomes GPIOC, r3 becomes GPIOF, r5 becomes the PF6 mask.
 * Exit: Fall through with the two port bases and one mask loaded.
 * Stack: No change.
 * Flags: MOVS updates N/Z. PRIMASK unchanged.
 * Why: Load the fixed port addresses without a literal pool or MMIO reads.
 */
.macro bases
    movw r2, #GPIOC_LOW
    movt r2, #GPIO_HIGH
    movw r3, #GPIOF_LOW
    movt r3, #GPIO_HIGH
    movs r5, #SCK
.endm

/* Entry: Inline delay. Rust supplies a positive iteration count for 10 us,
 *    or 8 us with rf-thumb-8us, at the qualified 154 MHz core upper limit.
 * Registers: r6 is scratch and counts down to zero.
 * Exit: Fall through when the count reaches zero. No MMIO in the loop.
 * Stack: No change.
 * Flags: SUBS sets NZCV and BNE tests Z. PRIMASK unchanged.
 * Why: Bound each phase by a fixed instruction loop with no polling dependency.
 */
.macro wait_phase
    movw r6, #{wait_loops}
.Lwait\@:
    subs r6, #1
    bne .Lwait\@
.endm

.section .text.uv98_rf_thumb_write_byte,"ax",%progbits
.p2align 1
.global uv98_rf_thumb_write_byte
.type uv98_rf_thumb_write_byte,%function
.thumb_func
/* Entry: uv98_rf_thumb_write_byte (AAPCS). r0 holds the byte in bits 7:0.
 *    r1 is 1 for a read address, 0 otherwise. PA8 CS is already low and PC9
 *    DATA is an output. GPIO ownership and the clock bound come from Rust.
 * Registers: r0 shifts outgoing bits left. r1 stays the turnaround flag.
 *    r2/r3 hold GPIOC/GPIOF, r4 counts bits, r5 holds the PF6 mask, r6 counts
 *    phase iterations and ip (r12) holds the PC9 mask.
 * Exit: Void. Eight rising edges send the byte MSB-first. SCK stays high,
 *    DATA stays output with the final bit latched, and CS is unchanged.
 * Stack: 16 B for r4-r6 and LR. No calls. Restore r4-r6 and pop the return
 *    address into PC.
 * Flags: NZCV are scratch. LSLS places each bit in C for ITE CS to select
 *    SCR or CLR. SUBS/BNE count phases and bits. CBZ tests r1 without using
 *    APSR. PRIMASK unchanged.
 * Why: Use atomic pin masks and hold each setup and high phase. A read
 *    address also needs a high hold before Rust releases DATA and lowers SCK.
 */
uv98_rf_thumb_write_byte:
    push {{r4-r6, lr}}
    bases
    lsls r0, #24
    movs r4, #8
    mov.w r12, #DATA
.Lwrite_bit:
    str r5, [r3, #CLR]
    lsls r0, #1
    ite cs
    strcs r12, [r2, #SCR]
    strcc r12, [r2, #CLR]
    wait_phase
    str r5, [r3, #SCR]
    wait_phase
    subs r4, #1
    bne .Lwrite_bit
    cbz r1, .Lwrite_done
    wait_phase                      // Read turnaround, still high and output.
.Lwrite_done:
    pop {{r4-r6, pc}}
.size uv98_rf_thumb_write_byte, .-uv98_rf_thumb_write_byte

.section .text.uv98_rf_thumb_read_word,"ax",%progbits
.p2align 1
.global uv98_rf_thumb_read_word
.type uv98_rf_thumb_read_word,%function
.thumb_func
/* Entry: uv98_rf_thumb_read_word (AAPCS). No arguments. PA8 CS is low, PC9
 *    DATA has been released to input, and PF6 SCK has just gone low. GPIO
 *    ownership and the clock bound come from Rust.
 * Registers: r0 accumulates the word. r2/r3 hold GPIOC/GPIOF, r4 counts bits,
 *    r5 holds the PF6 mask and r6 holds the GPIO sample, then the phase count.
 * Exit: Return a zero-extended 16-bit word in r0. SCK stays low after the
 *    final hold. Rust deselects CS and restores DATA output.
 * Stack: 16 B for r4-r6 and LR. No calls. Restore r4-r6 and pop the return
 *    address into PC.
 * Flags: NZCV are scratch. LSRS puts PC9 in C and ADCS appends C to r0.
 *    SUBS/BNE count phases and bits. PRIMASK unchanged.
 * Why: The first low phase covers tNXT from the address's falling edge to
 *    the first data clock. Sample once just after each rise, following the
 *    preceding low phase in which the chip drives the next bit.
 */
uv98_rf_thumb_read_word:
    push {{r4-r6, lr}}
    bases
    movs r0, #0
    movs r4, #16
    wait_phase                      // Rust has lowered SCK and released DATA.
.Lread_bit:
    str r5, [r3, #SCR]
    ldr r6, [r2, #IDT]               // Sample DATA prepared during SCK low.
    lsrs r6, #10                     // PC9 to carry.
    adcs r0, r0
    wait_phase
    str r5, [r3, #CLR]
    wait_phase
    subs r4, #1
    bne .Lread_bit
    pop {{r4-r6, pc}}
.size uv98_rf_thumb_read_word, .-uv98_rf_thumb_read_word
