.syntax unified
.thumb
.section .text.uv98_memmove, "ax", %progbits
.p2align 1

/* Entry: __wrap___aeabi_memmove and its 4/8 aliases. r0 = destination, r1 =
 *    source, r2 = byte length. Valid ranges may overlap. No access for zero
 *    length or identical pointers.
 * Registers: r0 stays fixed. r1 and r3 track source and destination. r2 tracks
 *    remaining bytes, temporarily biased by a trial subtraction. ip (r12) tests
 *    alignment and carries a byte or word. r4-r7 stage four words. The shared
 *    forward path can also use r8-r11.
 * Exit: Void AEABI helper. Destination receives the original source bytes. r0 is
 *    retained even on the shared path. r1-r3 and ip are scratch. BX LR or tail
 *    branch with original LR.
 * Stack: 0 B for scalar loops, 16 B for r4-r7 in either local block loop. The
 *    shared forward tail has no live frame here and needs up to 32 B in memcpy.
 *    Restore all used r4-r11.
 * Flags: NZCV are scratch. MOV keeps CMP flags for BHI. C means no borrow after
 *    SUBS and wrap after ADDS. PRIMASK unchanged.
 * Why: Choose direction by unsigned address order. If destination starts higher,
 *    copy from the end so unread bytes stay intact. Otherwise forward stores
 *    stay behind reads. The same rule works for disjoint spans.
 */
.global __wrap___aeabi_memmove
.type __wrap___aeabi_memmove, %function
.thumb_func
__wrap___aeabi_memmove:
    cbz     r2, .Ldone
    cmp     r0, r1
    beq     .Ldone
    mov     r3, r0
    bhi     .Lb_start
.ifdef UV98_SHARED_COPY
    /* dst < src: this specific forward-only implementation is overlap-safe.
     * Tail branch, no nested stack frame. Never call a generic libc memcpy. */
    b.w     __wrap___aeabi_memcpy
.else

    /* Equal low two bits let both pointers reach word alignment together.
     * Otherwise every transfer must stay byte-sized in this implementation. */
    eor.w   ip, r3, r1
    tst.w   ip, #3
    bne     .Lf_bytes
.Lf_align:
    tst.w   r1, #3
    beq     .Lf_aligned
    ldrb.w  ip, [r1], #1
    strb.w  ip, [r3], #1
    subs    r2, #1
    bne     .Lf_align
    bx      lr
.Lf_aligned:
    cmp     r2, #16
    blo     .Lf_words
    push    {r4-r7}
.Lf_block:
    ldmia   r1!, {r4-r7}
    stmia   r3!, {r4-r7}
    subs    r2, #16
    cmp     r2, #16
    bhs     .Lf_block
    pop     {r4-r7}
.Lf_words:
    cmp     r2, #4
    blo     .Lf_bytes
    ldr.w   ip, [r1], #4
    str.w   ip, [r3], #4
    subs    r2, #4
    b       .Lf_words
.Lf_bytes:
    cbz     r2, .Ldone
.Lf_byte:
    ldrb.w  ip, [r1], #1
    strb.w  ip, [r3], #1
    subs    r2, #1
    bne     .Lf_byte
.endif
.Ldone:
    bx      lr

/* Form exclusive ends first. Each pre-decrement then lands on the last
 * unread unit. LDMDB reads a whole block before STMDB overwrites any byte. */
.Lb_start:
    adds    r1, r1, r2
    adds    r3, r3, r2
    eor.w   ip, r3, r1
    tst.w   ip, #3
    bne     .Lb_bytes
.Lb_align:
    tst.w   r1, #3
    beq     .Lb_aligned
    ldrb.w  ip, [r1, #-1]!
    strb.w  ip, [r3, #-1]!
    subs    r2, #1
    bne     .Lb_align
    bx      lr
.Lb_aligned:
    /* Subtract each chunk before copying. Carry reports whether it fits;
     * restore the subtracted length once at the end of each loop. */
    subs    r2, #16
    blo     .Lb_blocks_done
    push    {r4-r7}
.Lb_block:
    ldmdb   r1!, {r4-r7}
    stmdb   r3!, {r4-r7}
    subs    r2, #16
    bhs     .Lb_block
    pop     {r4-r7}
.Lb_blocks_done:
    /* Undo the last -16 and try -4 in one step. Carry iff >=4 remain. */
    /* Example: 6 bytes left becomes -10 after the failed 16-byte trial.
     * Adding 12 gives 2 with carry: take one word, then two bytes. */
    adds    r2, #12
    blo     .Lb_words_done
.Lb_word:
    ldr.w   ip, [r1, #-4]!
    str.w   ip, [r3, #-4]!
    subs    r2, #4
    bhs     .Lb_word
/* On both incoming paths r2 is residual - 4 modulo 2^32. Restore the
 * true count here. Mixed-alignment copies jump past this correction. */
.Lb_words_done:
    adds    r2, #4
.Lb_bytes:
    cbz     r2, .Lb_done
.Lb_byte:
    ldrb.w  ip, [r1, #-1]!
    strb.w  ip, [r3, #-1]!
    subs    r2, #1
    bne     .Lb_byte
.Lb_done:
    bx      lr

.size __wrap___aeabi_memmove, . - __wrap___aeabi_memmove
.global __wrap___aeabi_memmove4
.thumb_set __wrap___aeabi_memmove4, __wrap___aeabi_memmove
.global __wrap___aeabi_memmove8
.thumb_set __wrap___aeabi_memmove8, __wrap___aeabi_memmove
