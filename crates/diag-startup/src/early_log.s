/* Pre-RAM TX-only diagnostics. No stack, data RAM, BL or callee-saved registers.
 * r12: bit31 UART ready, bit30 checksum frozen, bits28..29 field index,
 * bits25..27 digit/prefix index, bits20..24 frame descriptor index,
 * bits16..19 failure code nibble or GPIO lock index, low16 ASCII sum.
 * LR preserved. Even 255 per frame byte cannot carry out of the sum field.
 * UART byte helper's private tail-branch ABI: r0 byte, r3 Thumb continuation;
 * clobbers r1/r2/r12 only. Clock decode never writes a clock source/divider.
 */
.syntax unified
.thumb
.macro diag_load reg, value
    /* Repeated full-width addresses share a read-only literal per section.
     * Both forms preserve flags and run before RAM initialization. */
    .if ((\value >> 16) & 0xffff) != 0
        ldr \reg, =(\value)
    .else
        movw \reg, #(\value & 0xffff)
    .endif
.endm

.macro diag_send_r0
    /* The nearby continuation already includes the Thumb bit for BX r3. */
    adr.w r3, .Ltx_return\@+1
    b.w __diag_uart_byte
.Ltx_return\@:
.endm

.macro diag_byte value
    movs r0, #\value
    diag_send_r0
.endm

/* Each frame call emits a descriptor into Flash. There are no pointers
 * in RAM. Local continuations include the Thumb bit and preserve LR. */
.pushsection .rodata.__diag_uart_frame_descriptors, "a", %progbits
.balign 4
.global __diag_uart_frame_descriptors
.type __diag_uart_frame_descriptors, %object
__diag_uart_frame_descriptors:
.popsection
.set .Ldiag_frame_index, 0

/* Kinds: 0=constant, 1=MMIO word, 2=MMIO halfword, 3=IPSR,
 * 4=CONTROL, 5=MSP, 6=failure code, 7=GPIO port, 8=GPIO lock,
 * 9=GPIO pin mask. Kinds 6..9 use the separate fault tag in r12. */
.macro diag_frame code, ak=1, av=0xe0042000, bk=1, bv=0xe0042020, ck=2, cv=0x1ffff7e0, code_kind=0, tagged=0
    .if .Ldiag_frame_index > 31
        .error "UART frame descriptor index exceeds five bits"
    .endif
    .pushsection .rodata.__diag_uart_frame_descriptors, "a", %progbits
    .word (\ck << 12) | (\bk << 8) | (\ak << 4) | \code_kind
    .word \code, \av, \bv, \cv
    .word .Lframe_done\@ + 1
    .word 0, 0
    .popsection
    tst r12, #0x80000000
    beq .Lframe_done\@
    and r12, r12, #0x80000000
    .if \tagged
        bfi r12, r0, #16, #4
    .endif
    .if .Ldiag_frame_index != 0
        orr r12, r12, #(.Ldiag_frame_index << 20)
    .endif
    .set .Ldiag_frame_index, .Ldiag_frame_index + 1
    b.w __diag_uart_frame
.Lframe_done\@:
.endm

.macro diag_lookup_frame
    movw r0, #:lower16:__diag_uart_frame_descriptors
    movt r0, #:upper16:__diag_uart_frame_descriptors
    ubfx r1, r12, #20, #5
    add r0, r0, r1, lsl #5
.endm

.pushsection .rodata.diag_uart_prefix, "a", %progbits
.Ldiag_uart_prefix:
    .ascii "UV98D1 "
.popsection

.section .text.__diag_uart_frame, "ax", %progbits
.p2align 2
.global __diag_uart_frame
.type __diag_uart_frame, %function
.thumb_func
__diag_uart_frame:
.Lframe_prefix:
    movw r0, #:lower16:.Ldiag_uart_prefix
    movt r0, #:upper16:.Ldiag_uart_prefix
    ubfx r1, r12, #25, #3
    ldrb r0, [r0, r1]
    diag_send_r0
    add r12, r12, #0x02000000
    ubfx r1, r12, #25, #3
    cmp r1, #7
    bne .Lframe_prefix
.Lframe_field:
    orr r12, r12, #0x0e000000
.Lframe_digit:
    /* Reread each source for every digit, as in the original formatter.
     * CONTROL/MSP are stable, while MMIO fields remain best-effort samples. */
    diag_lookup_frame
    ubfx r2, r12, #28, #2
    ldr r3, [r0]
    lsls r1, r2, #2
    lsr r3, r3, r1
    and r3, r3, #15
    adds r0, #4
    ldr r0, [r0, r2, lsl #2]
    cmp r3, #0
    beq .Lframe_ascii
    cmp r3, #1
    beq .Lframe_word
    cmp r3, #2
    beq .Lframe_halfword
    cmp r3, #3
    beq .Lframe_ipsr
    cmp r3, #4
    beq .Lframe_control
    cmp r3, #5
    beq .Lframe_msp
    ubfx r1, r12, #16, #4
    cmp r3, #6
    beq .Lframe_failure
    movw r0, #:lower16:.Ldiag_gpio_lock_descriptors
    movt r0, #:upper16:.Ldiag_gpio_lock_descriptors
    add r0, r0, r1, lsl #3
    cmp r3, #9
    beq .Lframe_mask
    ldr r0, [r0]
    cmp r3, #8
    bne .Lframe_ascii
    ldr r0, [r0, #0x1c]
    b .Lframe_ascii
.Lframe_mask:
    ldr r0, [r0, #4]
    b .Lframe_ascii
.Lframe_failure:
    mov r0, r1
    movt r0, #0xe100
    b .Lframe_ascii
.Lframe_msp:
    mrs r0, MSP
    b .Lframe_ascii
.Lframe_control:
    mrs r0, CONTROL
    b .Lframe_ascii
.Lframe_ipsr:
    mrs r0, IPSR
    b .Lframe_ascii
.Lframe_halfword:
    ldrh r0, [r0]
    b .Lframe_ascii
.Lframe_word:
    ldr r0, [r0]
.Lframe_ascii:
    ubfx r1, r12, #25, #3
    lsls r1, r1, #2
    lsr r0, r0, r1
    and r0, r0, #15
    cmp r0, #10
    ite lo
    addlo r0, #48
    addhs r0, #55
    diag_send_r0
    tst r12, #0x0e000000
    beq .Lframe_field_done
    sub r12, r12, #0x02000000
    b .Lframe_digit
.Lframe_field_done:
    ubfx r1, r12, #28, #2
    cmp r1, #3
    beq .Lframe_checksum
    diag_byte 32
    add r12, r12, #0x10000000
    b .Lframe_field
.Lframe_checksum:
    orr r12, r12, #0x40000000
    diag_byte 42
    ubfx r0, r12, #4, #4
    cmp r0, #10
    ite lo
    addlo r0, #48
    addhs r0, #55
    diag_send_r0
    and r0, r12, #15
    cmp r0, #10
    ite lo
    addlo r0, #48
    addhs r0, #55
    diag_send_r0
    diag_byte 13
    diag_byte 10
    /* Drain TC before a caller may change APB2. Timeout disables further TX. */
    tst r12, #0x80000000
    beq .Lframe_return
    diag_load r0, 0x40011400
    movw r1, #8192
.Lframe_drain:
    ldr r2, [r0]
    tst r2, #0x40
    bne .Lframe_return
    subs r1, #1
    bne .Lframe_drain
    bic r12, r12, #0x80000000
.Lframe_return:
    diag_lookup_frame
    ldr r3, [r0, #20]
    bx r3
.size __diag_uart_frame, . - __diag_uart_frame
.ltorg

/* Result r3=rounded USART DIV. Accept direct HICK, or exact known HICK PLL
 * parameters (48, 96 or 150 MHz); AHB/APB2 prescalers decoded per vendor CRM tables.
 * Caller repeats decode and compares divisor to reject visible clock changes.
 */
.macro diag_baud bad
    diag_load r0, 0x40023800
    ldr r1, [r0, #8]
    and r2, r1, #15
    cmp r2, #0
    beq .Lhick\@
    cmp r2, #10
    bne.w \bad
    ldr r2, [r0]
    diag_load r3, 0x03000003
    and r2, r2, r3
    cmp r2, r3
    bne.w \bad
    ldr r2, [r0, #4]
    diag_load r3, 0x00477fcf
    and r2, r2, r3
    diag_load r3, 0x000112c1
    cmp r2, r3
    beq .Lpll150\@
    diag_load r3, 0x00021801
    cmp r2, r3
    beq .Lpll96\@
    diag_load r3, 0x00031801
    cmp r2, r3
    bne.w \bad
    diag_load r3, 48000000
    b .Lpll_check\@
.Lpll96\@:
    diag_load r3, 96000000
    b .Lpll_check\@
.Lpll150\@:
    diag_load r3, 150000000
.Lpll_check\@:
    ldr r2, [r0, #0xa0]
    tst r2, #0x1000
    beq.w \bad
    b .Lbus\@
.Lhick\@:
    ldr r2, [r0]
    and r2, r2, #3
    cmp r2, #3
    bne.w \bad
    diag_load r3, 8000000
    ldr r2, [r0, #0xa0]
    and r2, r2, #0x5000
    cmp r2, #0x5000
    bne .Ldirect_div\@
    diag_load r3, 48000000
.Ldirect_div\@:
    ldr r2, [r0, #0xa4]
    ubfx r2, r2, #16, #3
    cmp r2, #4
    bhi.w \bad
    lsr r3, r3, r2
.Lbus\@:
    ubfx r2, r1, #4, #4
    cmp r2, #8
    blo .Lapb\@
    cmp r2, #12
    ite lo
    sublo r2, #7
    subhs r2, #6
    lsr r3, r3, r2
.Lapb\@:
    ubfx r2, r1, #13, #3
    cmp r2, #4
    blo .Lrounded\@
    subs r2, #3
    lsr r3, r3, r2
.Lrounded\@:
    movw r2, #57600
    add r3, r3, r2
    diag_load r2, 115200
    udiv r3, r3, r2
    cmp r3, #16
    blo.w \bad
    movw r2, #65535
    cmp r3, r2
    bhi.w \bad
.endm

/* Only after the stock-compatible HICK8 bootstrap and DMA/USB quiesce.
 * This diagnostic target is explicitly for the physically observed F423.
 * GPIOA PA11 alone is owned; identity guards still precede every RF request.
 * Unknown clock/locked TX does not stop original startup: logging is absent.
 * Init has no frame output; terminal caller attempts RF low requests first. */
.macro diag_uart_init
    /* r12[17:16] selects the caller; the low half starts clear. */
.Lbaud_sample\@:
    diag_baud .Luart_absent\@
    uxth r1, r12
    cbnz r1, .Lbaud_compare\@
    orr r12, r12, r3
    b .Lbaud_sample\@
.Lbaud_compare\@:
    cmp r3, r1
    bne.w .Luart_absent\@
    /* Retain DIV in r12 while r0-r3 perform independent GPIO/CRM setup. */
    diag_modify 0x40023830, 0, 1
    ldr r1, [r0]
    tst r1, #1
    beq.w .Luart_absent\@
    diag_load r0, 0x4002001c
    ldr r1, [r0]
    tst r1, #0x10000
    beq .Ltx_unlocked\@
    tst r1, #0x800
    bne.w .Luart_absent\@
.Ltx_unlocked\@:
    diag_modify 0x40023844, 0, 0x20
    ldr r1, [r0]
    tst r1, #0x20
    beq.w .Luart_absent\@
    diag_modify 0x40023824, 0, 0x20
    diag_modify 0x40023824, 0x20, 0
    diag_load r0, 0x40011400
    movs r1, #0
    str r1, [r0, #12]
    str r1, [r0, #16]
    str r1, [r0, #20]
    uxth r2, r12
    str r2, [r0, #8]
    movw r1, #0x2008
    str r1, [r0, #12]
    /* Proven stock TX AF8, push-pull, STRONGER drive1, no pulls. */
    diag_modify 0x40020004, 0x800, 0
    diag_modify 0x40020008, 0x00c00000, 0x00400000
    diag_modify 0x4002000c, 0x00c00000, 0
    diag_modify 0x40020024, 0x0000f000, 0x00008000
    diag_modify 0x40020000, 0x00c00000, 0x00800000
    dsb
    orr.w r12, r12, #0x80000000
.Luart_absent\@:
    lsr.w r12, r12, #16
    lsl.w r12, r12, #16
.endm

.section .text.__diag_uart_byte, "ax", %progbits
.global __diag_uart_byte
.type __diag_uart_byte, %function
.thumb_func
__diag_uart_byte:
    tst r12, #0x80000000
    beq .Lbyte_return
    movw r1, #8192
.Lbyte_poll:
    diag_load r2, 0x40011400
    ldr r2, [r2]
    tst r2, #0x80
    bne .Lbyte_ready
    subs r1, #1
    bne .Lbyte_poll
    bic r12, r12, #0x80000000
    b .Lbyte_return
.Lbyte_ready:
    diag_load r2, 0x40011404
    str r0, [r2]
    tst r12, #0x40000000
    it eq
    addeq r12, r12, r0
.Lbyte_return:
    bx r3
.size __diag_uart_byte, . - __diag_uart_byte
.ltorg
