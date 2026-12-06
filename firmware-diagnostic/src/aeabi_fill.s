.syntax unified
.thumb
.section .text.uv98_eabi_fill, "ax", %progbits
.p2align 1

/* Forward copies (also used by memmove when dst < src). The generic entry never reads before or past
 * the source. Peel matching alignment, otherwise use byte accesses only.
 * AEABI copy4 and copy8 guarantee aligned pointers, not a multiple length.
 * Keep r0 unchanged. No floating-point registers or unaligned transfers. */
.global __wrap___aeabi_memcpy
.type __wrap___aeabi_memcpy, %function
.thumb_func
__wrap___aeabi_memcpy:
    eor.w   r3, r0, r1
    lsls    r3, r3, #30
    mov     r3, r0
    bne     .Lcopy_mixed
.Lcopy_align:
    tst     r1, #3
    beq     .Lcopy_words
    cmp     r2, #0
    beq     .Lcopy_done
    ldrb    ip, [r1], #1
    strb    ip, [r3], #1
    subs    r2, #1
    b       .Lcopy_align
.size __wrap___aeabi_memcpy, . - __wrap___aeabi_memcpy

.global __wrap___aeabi_memcpy4
.type __wrap___aeabi_memcpy4, %function
.thumb_func
__wrap___aeabi_memcpy4:
    mov     r3, r0
.Lcopy_words:
    cmp     r2, #32
    blo     .Lcopy_half
    push    {r4-r11}
.Lcopy_block:
    ldmia   r1!, {r4-r11}
    stmia   r3!, {r4-r11}
    subs    r2, #32
    cmp     r2, #32
    bhs     .Lcopy_block
    pop     {r4-r11}
    cbnz    r2, .Lcopy_half
    bx      lr
.Lcopy_half:
    cmp     r2, #16
    blo     .Lcopy_small
    push    {r4-r7}
    ldmia   r1!, {r4-r7}
    stmia   r3!, {r4-r7}
    pop     {r4-r7}
    subs    r2, #16
    bne     .Lcopy_small
    bx      lr
.Lcopy_small:
    cmp     r2, #4
    blo     .Lcopy_bytes
.Lcopy_word:
    ldr     ip, [r1], #4
    str     ip, [r3], #4
    subs    r2, #4
    beq     .Lcopy_done
    cmp     r2, #4
    bhs     .Lcopy_word
    b       .Lcopy_byte     /* exactly 1..3 bytes remain; skip the zero test */
    /* Different alignment: avoid unaligned words and out-of-range reads.
     * Sixteen byte pairs amortize loop overhead even on odd addresses. */
.Lcopy_mixed:
    cmp     r2, #16
    blo     .Lcopy_bytes
    push    {r4, r5}
.Lmixed_block:
    .irp    offset, 0, 2, 4, 6, 8, 10, 12, 14
    ldrb    r4, [r1, #\offset]
    ldrb    r5, [r1, #(\offset + 1)]
    strb    r4, [r3, #\offset]
    strb    r5, [r3, #(\offset + 1)]
    .endr
    adds    r1, #16
    adds    r3, #16
    subs    r2, #16
    cmp     r2, #16
    bhs     .Lmixed_block
    pop     {r4, r5}
.Lcopy_bytes:
    cbz     r2, .Lcopy_done
.Lcopy_byte:
    ldrb    ip, [r1], #1
    strb    ip, [r3], #1
    subs    r2, #1
    bne     .Lcopy_byte
.Lcopy_done:
    bx      lr
.size __wrap___aeabi_memcpy4, . - __wrap___aeabi_memcpy4
.global __wrap___aeabi_memcpy8
.thumb_set __wrap___aeabi_memcpy8, __wrap___aeabi_memcpy4

/* AEABI fill takes dst, length and byte. Align the cursor before word
 * stores and keep the final one to three bytes inside the request. */
.global __wrap___aeabi_memclr
.type __wrap___aeabi_memclr, %function
.thumb_func
__wrap___aeabi_memclr:
    movs    r2, #0
    b       __wrap___aeabi_memset
.size __wrap___aeabi_memclr, . - __wrap___aeabi_memclr
.global __wrap___aeabi_memclr4
.thumb_set __wrap___aeabi_memclr4, __wrap___aeabi_memclr
.global __wrap___aeabi_memclr8
.thumb_set __wrap___aeabi_memclr8, __wrap___aeabi_memclr

.global __wrap___aeabi_memset
.type __wrap___aeabi_memset, %function
.thumb_func
__wrap___aeabi_memset:
    mov     r3, r0
    cmp     r1, #4
    blo     .Lfill_tail
    uxtb    r2, r2
    orr.w   r2, r2, r2, lsl #8
    orr.w   r2, r2, r2, lsl #16
.Lfill_align:
    tst.w   r3, #3
    beq     .Lfill_aligned
    strb    r2, [r3], #1
    subs    r1, #1
    b       .Lfill_align
.Lfill_aligned:
    cmp     r1, #32
    blo     .Lfill_words
    push    {r4-r7}
    mov     r4, r2
    mov     r5, r2
    mov     r6, r2
    mov     r7, r2
.Lfill_block:
    stmia   r3!, {r4-r7}
    stmia   r3!, {r4-r7}
    subs    r1, #32
    cmp     r1, #32
    bhs     .Lfill_block
    pop     {r4-r7}
.Lfill_words:
    cmp     r1, #4
    blo     .Lfill_tail
    str     r2, [r3], #4
    subs    r1, #4
    b       .Lfill_words
.Lfill_tail:
    cbz     r1, .Lfill_done
.Lfill_byte:
    strb    r2, [r3], #1
    subs    r1, #1
    bne     .Lfill_byte
.Lfill_done:
    bx      lr
.size __wrap___aeabi_memset, . - __wrap___aeabi_memset
.global __wrap___aeabi_memset4
.thumb_set __wrap___aeabi_memset4, __wrap___aeabi_memset
.global __wrap___aeabi_memset8
.thumb_set __wrap___aeabi_memset8, __wrap___aeabi_memset
