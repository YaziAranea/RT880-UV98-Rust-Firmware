/* Stackless UART application observer. No RF, LCD, NOR, WDT, Flash/PWC writes.
 * No debugger-ID gate. First complete frame precedes every ID-register read.
 * r4-r11 retain entry snapshots until sent; r12 holds UART-ready/checksum.
 * UART helper tail ABI: r0 byte, r3 Thumb continuation; r1/r2/r12 scratch.
 * Reset never returns; caller registers need not be restored.
 */
.syntax unified
.thumb

/* Entry: Inline assembler macro taking a destination register and a numeric constant.
 * Registers: The destination receives the low half via MOVW then the high half via MOVT.
 *   All other registers preserved.
 * Exit: Falls through with the full 32-bit value loaded.
 * Stack: No stack or literal-pool read.
 * Flags: APSR and PRIMASK unchanged.
 * Why: Materialize an address or value without a data read or a RAM dependency.
 */
.macro load32 reg, value
    movw \reg, #(\value & 0xffff)
    movt \reg, #((\value >> 16) & 0xffff)
.endm
/* Entry: Inline macro taking an MMIO word address and clear/set masks.
 * Registers: r0 is the address, r1 the old then modified word, r2 each mask in turn. r3-r12
 *   and LR preserved.
 * Exit: Stores (old value AND NOT clear) OR set, then falls through with the address still
 *   in r0.
 * Stack: No stack access.
 * Flags: APSR and PRIMASK unchanged.
 * Why: Change selected peripheral fields without replacing the entire register.
 */
.macro modify address, clear, set
    load32 r0, \address
    ldr r1, [r0]
    load32 r2, \clear
    bic r1, r1, r2
    load32 r2, \set
    orr r1, r1, r2
    str r1, [r0]
.endm
/* Entry: Inline macro taking an MMIO word address, mask and expected masked value.
 * Registers: r0 is the address, r1 the masked sampled value, r2 mask/reference, r3
 *   countdown. r4-r12 and LR preserved.
 * Exit: Falls through on match or branches to ProbeStop after 100000 mismatches.
 * Stack: No stack access.
 * Flags: CMP and SUBS set APSR condition flags. PRIMASK unchanged by the poll.
 * Why: Put a finite budget on each hardware readiness check.
 */
.macro poll address, mask, expected
    load32 r0, \address
    load32 r3, 100000
.Lpoll\@:
    ldr r1, [r0]
    load32 r2, \mask
    and r1, r1, r2
    load32 r2, \expected
    cmp r1, r2
    beq .Lpolled\@
    subs r3, #1
    bne .Lpoll\@
    b.w ProbeStop
.Lpolled\@:
.endm
/* Entry: Inline delay/barriers after a clock-divider change. No register operands.
 * Registers: All general-purpose registers and LR preserved.
 * Exit: Falls through after 40 NOPs, DSB and ISB.
 * Stack: No stack access.
 * Flags: APSR and PRIMASK unchanged.
 * Why: Allow settling time, complete prior accesses and synchronize following instructions.
 */
.macro settle
    .rept 40
        nop
    .endr
    dsb
    isb
.endm
/* Entry: Inline private call. r0 holds the byte and r12 holds UART-ready/checksum state.
 *   Caller has already ensured ready.
 * Registers: r3 becomes this expansion's Thumb continuation. ProbeUartByte uses r1 and r2
 *   as scratch and can update r12. r0, r4-r11 and LR preserved.
 * Exit: B to ProbeUartByte. Successful sends resume at the local label; byte timeout
 *   branches to ProbeStop.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch in the helper. PRIMASK unchanged on return.
 * Why: Avoid consuming LR or a stack slot while preserving the snapshots in r4-r11.
 */
.macro send_r0
    movw r3, #:lower16:.Lsent\@
    movt r3, #:upper16:.Lsent\@
    orr r3, r3, #1
    b.w ProbeUartByte
.Lsent\@:
.endm
/* Entry: Inline macro taking an immediate byte. r12 holds UART state.
 * Registers: r0 becomes the byte and r3 the continuation. r1/r2 are transmit scratch; r12
 *   can update. r4-r11 and LR preserved.
 * Exit: Sends one byte and falls through or stops on byte timeout.
 * Stack: No stack access.
 * Flags: MOVS and the transmit helper affect APSR condition flags. PRIMASK unchanged on
 *   return.
 * Why: Route literal bytes through the shared TX and checksum code.
 */
.macro byte value
    movs r0, #\value
    send_r0
.endm
/* kind0=constant, kind1=CPU register. No MMIO reads inside a frame. */
/* Entry: Inline macro. kind zero selects an immediate, kind one a stable input register.
 *   Register operands at these call sites are among r4-r11; r0-r3 are scratch across sends.
 * Registers: r0 becomes value then ASCII nibble, r3 the per-byte continuation. r1/r2 belong
 *   to the helper, r12 holds TX/checksum state. Source snapshot registers and LR preserved.
 * Exit: Emits eight uppercase hex digits from most to least significant nibble. Timeout
 *   stops the probe.
 * Stack: No stack access.
 * Flags: LSRS/CMP and the helper affect APSR condition flags. PRIMASK unchanged on return.
 * Why: Unroll in the assembler so the register snapshot can be reread for each digit
 *   without a live loop counter.
 */
.macro hexword kind, value
    .irp shift,28,24,20,16,12,8,4,0
        .if \kind == 0
            load32 r0, \value
        .else
            mov r0, \value
        .endif
        .if \shift != 0
            lsrs r0, r0, #\shift
        .endif
        and r0, r0, #15
        cmp r0, #10
        ite lo
        addlo r0, #48
        addhs r0, #55
        send_r0
    .endr
.endm
/* Entry: Inline macro with a literal code, three optional fields and their kinds. r12 bit
 *   31 is UART-ready. Register inputs use r4-r11 snapshots.
 * Registers: r0 carries digits and UART status address, r1 counts drain polls, r2 holds
 *   status and r3 holds byte continuations. r12 keeps ready, frozen bit and ASCII sum.
 *   r4-r11 and LR preserved.
 * Exit: Stops if UART is unavailable or any wait times out. Success writes prefix, four hex
 *   words, asterisk, low sum byte in hex and CR/LF, then waits for the last byte to finish.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged on fallthrough.
 * Why: Emit a self-checking frame and finish sending it before the next potentially
 *   faulting MMIO read.
 */
.macro frame code, ak=0, av=0, bk=0, bv=0, ck=0, cv=0
    tst r12, #0x80000000
    beq.w ProbeStop
    and r12, r12, #0x80000000
    .irp char,85,86,57,56,68,49,32
        byte \char
    .endr
    hexword 0, \code
    byte 32
    hexword \ak, \av
    byte 32
    hexword \bk, \bv
    byte 32
    hexword \ck, \cv
    orr r12, r12, #0x40000000
    byte 42
    ubfx r0, r12, #4, #4
    cmp r0, #10
    ite lo
    addlo r0, #48
    addhs r0, #55
    send_r0
    and r0, r12, #15
    cmp r0, #10
    ite lo
    addlo r0, #48
    addhs r0, #55
    send_r0
    byte 13
    byte 10
    /* Full TDC drain; no clock change or ID read can overtake a frame. */
    load32 r0, 0x40011400
    movw r1, #8192
.Ldrain\@:
    ldr r2, [r0]
    tst r2, #0x40
    bne .Ldrained\@
    subs r1, #1
    bne .Ldrain\@
    mov.w r12, #0
    b.w ProbeStop
.Ldrained\@:
.endm

.section .vector_table, "a", %progbits
.global ProbeVectors
.type ProbeVectors, %object
/* Entry: Vector data consumed by the Cortex-M at reset and exception entry. The vector is
 *   not executable code.
 * Registers: Word zero supplies MSP, word one supplies the Reset Thumb entry, and the
 *   remaining words point to ProbeFault.
 * Exit: Hardware transfers control to Reset or the common exception handler.
 * Stack: Hardware initializes MSP from the first vector on vector-driven reset. Exception
 *   entry can write a hardware stack frame.
 * Flags: The table itself changes no flags or interrupt mask; handlers control PRIMASK.
 * Why: Define a known initial stack pointer and common endpoint for any unexpected
 *   exception.
 */
ProbeVectors:
    .word 0x200099c8
    .word Reset
    /* Same Reset address as the known working stock. Reserved entries point
       to the one terminal handler too; all configurable interrupts are masked. */
    .rept 174
        .word ProbeFault
    .endr
.size ProbeVectors, . - ProbeVectors

.section .text.Reset, "ax", %progbits
.global Reset
.type Reset, %function
.thumb_func
/* Entry: Application reset entry. No ABI arguments or usable return continuation assumed.
 *   It captures inherited CPU context before replacing MSP.
 * Registers: r0-r3 are transfer, polling and UART scratch. r4-r6 save CONTROL, IPSR and
 *   MSP; r7-r11 save CRM words. Later r4 holds ID readbacks. r12 carries TX state. LR is
 *   not used for return.
 * Exit: Masks configurable interrupts, installs its vector base, samples inherited
 *   context/clocks, normalizes HICK, sends UART observations and branches to ProbeStop.
 *   Every failure also stops, possibly through ProbeFault.
 * Stack: Explicitly loads MSP but performs no stack access. Exceptions can stack a hardware
 *   frame.
 * Flags: APSR condition flags are scratch. CPSID i sets PRIMASK and the probe never
 *   unmasks.
 * Why: Observe the inherited environment with minimal dependencies before taking any
 *   ID-register read.
 */
Reset:
    /* Clear before any MMIO: an early exception must not infer UART-ready from
       an inherited arbitrary r12 value. Context is observed, not rejected. */
    mov.w r12, #0
    mrs r4, CONTROL
    mrs r5, IPSR
    mrs r6, MSP
    cpsid i
    load32 r0, 0x200099c8
    msr MSP, r0
    load32 r0, 0xe000ed08
    load32 r1, 0x08002800
    str r1, [r0]
    dsb
    isb

    /* Entry: Snapshot phase after VTOR update and before any clock configuration changes.
     * Registers: r0 = CRM base. r7 = CRM control, r8 = configuration, r9 = misc1, r10 =
     *   misc2, r11 = PLL configuration. r4-r6 keep CPU snapshots, r12 remains clear.
     * Exit: Falls through with five inherited clock words that survive frame formatting.
     * Stack: No stack access.
     * Flags: APSR and PRIMASK unchanged.
     * Why: Report entry clock state even after changing the clock to enable known UART
     *   timing.
     */
    load32 r0, 0x40023800
    ldr r7, [r0]
    ldr r8, [r0, #8]
    ldr r9, [r0, #0xa0]
    ldr r10, [r0, #0xa4]
    ldr r11, [r0, #4]

    /* Entry: Interrupt and bus quiesce phase. PRIMASK has already been set.
     * Registers: r0/r1 carry system/peripheral addresses, clear values or bank pointers. r2
     *   holds the all-ones bank mask or a register mask; r3 counts banks. r4-r12 and LR
     *   preserved.
     * Exit: Stops SysTick, disables and clears NVIC banks and pending PendSV/SysTick,
     *   clears selected sleep bits, then gates and resets inherited DMA/OTG activity.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: Prevent inherited activity from interfering with the clock transition and PA11
     *   setup.
     */
    load32 r0, 0xe000e010
    movs r1, #0
    str r1, [r0]
    str r1, [r0, #4]
    str r1, [r0, #8]
    /* CMSIS Cortex-M4 ICER/ICPR arrays contain eight banks. Writes to absent
       IRQ bits are ignored by the architecture; no ICTR gate can hide output. */
    load32 r0, 0xe000e180
    load32 r1, 0xe000e280
    mvn r2, #0
    movs r3, #8
.Lclear_nvic:
    str r2, [r0], #4
    str r2, [r1], #4
    subs r3, #1
    bne .Lclear_nvic
    load32 r0, 0xe000ed04
    load32 r1, 0x0a000000
    str r1, [r0]
    modify 0xe000ed10, 6, 0
    /* Stop inherited DMA/OTG masters before taking PA11 from USB. */
    modify 0x40023830, 0x01400000, 0
    modify 0x40023834, 0x00000080, 0
    modify 0x40023810, 0, 0x01400000
    modify 0x40023814, 0, 0x00000080
    dsb

    /* Entry: Clock normalization after bus quiesce, with inherited snapshots still live in
     *   r4-r11.
     * Registers: r0-r2 hold CRM addresses, transfer values and masks. r3 counts polls.
     *   r4-r12 and LR preserved.
     * Exit: Switches to slow direct HICK before reducing AHB/APB2 dividers and restoring
     *   HICK8. Verifies masked readback; timeout stops.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: Bootstrap a known APB2 frequency without deriving timing from inherited PLL/HEXT
     *   settings.
     */
    /* Establish direct HICK8, without depending on the inherited PLL/HEXT
       frequency. Preserve HICKDIV bit12, PLL/HEXT config and APB1 divisor.
       This uses stock/vendor operations composed into a smaller sequence. */
    modify 0x400238a4, 0x30, 0x30
    modify 0x40023800, 0, 1
    poll 0x40023800, 2, 2
    modify 0x400238a4, 0x00070000, 0x00040000
    settle
    modify 0x400238a0, 0x00004000, 0
    modify 0x40023808, 3, 0
    poll 0x40023808, 12, 0
    /* At HICK8/16, reduce AHB/APB2 divisors before raising direct HICK to8M. */
    modify 0x40023808, 0x0000e0f0, 0
    modify 0x400238a4, 0x00070000, 0
    settle
    modify 0x400238a4, 0x30, 0
    poll 0x40023800, 3, 3
    poll 0x40023808, 0x0000e0ff, 0
    poll 0x400238a0, 0x00004000, 0
    poll 0x400238a4, 0x00070030, 0

    /* Entry: UART ownership phase after HICK8 normalization. Only PA11 is selected for TX.
     * Registers: r0 addresses USART, CRM and GPIO registers, r1 holds configuration, r2
     *   modify mask. r4-r11 and LR preserved. r12 becomes UART-ready on completion.
     * Exit: Enables peripheral clocks, resets/programs USART with divisor 69, configures
     *   PA11 alternate function and falls through with ready set. This software flag
     *   does not verify the clock gates, pin lock, pin voltage or UART transmission.
     * Stack: No stack access.
     * Flags: MOVS can update APSR. PRIMASK remains set.
     * Why: Use the known PA11 TX configuration with 8 MHz APB2 and a rounded divisor for
     *   115200 baud.
     */
    /* Exact stock PA11 AF8 / push-pull / STRONGER drive1 / no pull.
       Only this pin changes. PA12 and every radio control pin are untouched. */
    modify 0x40023830, 0, 1
    dsb
    modify 0x40023844, 0, 0x20
    dsb
    modify 0x40023824, 0, 0x20
    modify 0x40023824, 0x20, 0
    load32 r0, 0x40011400
    movs r1, #0
    str r1, [r0, #12]
    str r1, [r0, #16]
    str r1, [r0, #20]
    movs r1, #69
    str r1, [r0, #8]
    modify 0x40020004, 0x00000800, 0
    modify 0x40020008, 0x00c00000, 0x00400000
    modify 0x4002000c, 0x00c00000, 0
    modify 0x40020024, 0x0000f000, 0x00008000
    load32 r0, 0x4001140c
    movw r1, #0x2008
    str r1, [r0]
    modify 0x40020000, 0x00c00000, 0x00800000
    dsb
    mov.w r12, #0x80000000

    /* Entry: UART report phase with r12 ready and r4-r11 holding entry snapshots.
     * Registers: r0-r3 and r12 are per-frame scratch. r4-r11 remain live across these
     *   initial frames.
     * Exit: Emits and drains frames 0x200 through 0x203, or stops on a transmit timeout.
     * Stack: No stack access.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: Get a complete baseline frame and inherited snapshots out before any possibly
     *   faulting identification read.
     */
    /* No MMIO ID register has been read yet. */
    frame 0x200, 0, 0x00000102
    frame 0x201, 1, r4, 1, r5, 1, r6
    frame 0x202, 1, r7, 1, r8
    frame 0x203, 1, r9, 1, r10, 1, r11

    /* Entry: MMIO observation phase after entry snapshots were sent. Requires a working TX
     *   path.
     * Registers: r4 now holds each ID word/halfword. r0 is a read address or byte/formatter
     *   scratch, r1-r3 are formatter scratch, r12 is TX/checksum state. r5-r11 and LR
     *   preserved.
     * Exit: Reports each address, attempts its read and emits the value if it returns. If
     *   all reads succeed, emits 0x220 then branches to ProbeStop.
     * Stack: No stack access by these instructions. A fault can trigger hardware stacking.
     * Flags: APSR condition flags are scratch. PRIMASK remains set.
     * Why: The last drained address frame identifies which read was about to occur if
     *   execution faults.
     */
    frame 0x210, 0, 0xe000ed00
    load32 r0, 0xe000ed00
    ldr r4, [r0]
    frame 0x211, 1, r4
    frame 0x212, 0, 0xe0042000
    load32 r0, 0xe0042000
    ldr r4, [r0]
    frame 0x213, 1, r4
    frame 0x214, 0, 0xe0042020
    load32 r0, 0xe0042020
    ldr r4, [r0]
    frame 0x215, 1, r4
    frame 0x216, 0, 0x1ffff7e0
    load32 r0, 0x1ffff7e0
    ldrh r4, [r0]
    frame 0x217, 1, r4
    frame 0x220
    b.w ProbeStop
.size Reset, . - Reset

.section .text.ProbeUartByte, "ax", %progbits
.global ProbeUartByte
.type ProbeUartByte, %function
.thumb_func
/* Entry: Private B entry. r0 = byte, r3 = Thumb continuation, r12 = UART-ready/checksum
 *   state. Requires the caller to have checked ready.
 * Registers: r1 counts TXE polls, r2 accesses USART status/data, r12 may accumulate the
 *   byte. r0, r3, r4-r11 and LR preserved.
 * Exit: If TXE asserts, writes the byte and accumulates it unless frozen, then BX r3. On
 *   timeout, clears r12 and branches to ProbeStop.
 * Stack: No stack access.
 * Flags: APSR condition flags are scratch. PRIMASK unchanged until ProbeStop sets it.
 * Why: Keep the report bounded and use the same checksum accounting for every emitted byte.
 */
ProbeUartByte:
    movw r1, #8192
.Lbyte_poll:
    load32 r2, 0x40011400
    ldr r2, [r2]
    tst r2, #0x80
    bne .Lbyte_ready
    subs r1, #1
    bne .Lbyte_poll
    mov.w r12, #0
    b.w ProbeStop
.Lbyte_ready:
    load32 r2, 0x40011404
    str r0, [r2]
    tst r12, #0x40000000
    it eq
    addeq r12, r12, r0
    bx r3
.size ProbeUartByte, . - ProbeUartByte

.section .text.ProbeFault, "ax", %progbits
.global ProbeFault
.type ProbeFault, %function
.thumb_func
/* Entry: Common vector entry. IPSR identifies the active exception. Live r12 bit 31 is used
 *   as a readiness hint; no stacked register is read.
 * Registers: r4 holds IPSR, r5 holds CFSR, r6 holds HFSR. r0-r3 and r12 are clobbered by
 *   reporting. r7-r11 and LR are untouched.
 * Exit: Masks configurable interrupts. If ready is clear, stops directly. Otherwise
 *   attempts fault frame E2FF0000 and then stops; no exception return.
 * Stack: No software stack access. Cortex-M can have saved a hardware exception frame on
 *   entry.
 * Flags: APSR condition flags are scratch. CPSID i sets PRIMASK.
 * Why: Report fault state when USART appears initialized without parsing the potentially
 *   unavailable exception stack.
 */
ProbeFault:
    cpsid i
    tst r12, #0x80000000
    beq.w ProbeStop
    mrs r4, IPSR
    load32 r0, 0xe000ed28
    ldr r5, [r0]
    ldr r6, [r0, #4]
    frame 0xe2ff0000, 1, r4, 1, r5, 1, r6
    b.w ProbeStop
.size ProbeFault, . - ProbeFault

.section .text.ProbeStop, "ax", %progbits
.global ProbeStop
.type ProbeStop, %function
.thumb_func
/* Entry: No-return endpoint from Reset, fault handling or timeout. No arguments.
 * Registers: All general-purpose registers and LR untouched.
 * Exit: Masks configurable interrupts, completes prior explicit memory accesses with DSB
 *   and loops on WFI. Any return from WFI repeats the wait.
 * Stack: No explicit stack access in this loop. Exception delivery can still stack in
 *   hardware.
 * Flags: APSR unchanged. CPSID i sets PRIMASK.
 * Why: Park without returning into an unknown incoming context.
 */
ProbeStop:
    cpsid i
    dsb
.Lhalt:
    wfi
    b .Lhalt
.size ProbeStop, . - ProbeStop
