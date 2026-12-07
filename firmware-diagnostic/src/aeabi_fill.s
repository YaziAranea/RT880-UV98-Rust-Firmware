.syntax unified
.thumb
.section .text.uv98_eabi_fill, "ax", %progbits
.p2align 1

/* Entry: __wrap___aeabi_memcpy. r0 = destination, r1 = source, r2 = byte count.
 *    The 4/8 entries below require aligned pointers. Public memcpy callers
 *    supply disjoint ranges.
 * Registers: r0 is immutable. r1 walks the source. r2 counts bytes left. r3
 *    tests alignment then walks the destination. ip (r12) carries a scalar.
 *    r4-r11 stage up to eight words or r4-r5 carry two separate bytes.
 * Exit: Void. r0 still holds the destination. r1-r3 and ip are volatile. All
 *    paths return via the incoming LR, including a tail entry from memmove.
 * Stack: 0 B for scalar transfers. Save and restore r4-r11 (32 B), r4-r7 (16 B)
 *    or r4-r5 (8 B) only around the matching loop. Frames never overlap.
 * Flags: NZCV are scratch. LSLS sets Z if the low two address bits agree. MOV
 *    preserves Z for BNE. CMP/BHS use unsigned lengths. PRIMASK unchanged.
 * Why: When alignment matches, consume up to three bytes to align both pointers.
 *    Otherwise stay byte-wide. The memmove tail relies on increasing address
 *    order even within an unrolled block.
 */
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

/* Entry: __wrap___aeabi_memcpy4 and memcpy8 alias. Same byte count in r2, both
 *    r0 and r1 aligned to the indicated boundary.
 * Registers: r3 starts at r0. Join the generic copy at .Lcopy_words with
 *    identical register roles. r4-r11 are restored when used.
 * Exit: Same as memcpy. A final partial word uses byte loads and stores.
 * Stack: 0, 16 or 32 B, never nested. The mixed-alignment path is unreachable
 *    from this entry.
 * Flags: APSR.NZCV are scratch. PRIMASK is unchanged.
 * Why: Bypass alignment tests. After full 32-byte blocks there can be at most
 *    one 16-byte block, then up to three words and three bytes.
 */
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
     * Eight byte pairs amortize loop overhead even on odd addresses. */
.Lcopy_mixed:
    cmp     r2, #16
    blo     .Lcopy_bytes
    push    {r4, r5}
.Lmixed_block:
    /* Eight pairs cover 16 bytes. Advance the base registers only after
     * the last pair, so each expansion uses offsets from the same base. */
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

/* Entry: __wrap___aeabi_memclr and its 4/8 aliases. r0 = destination, r1 = byte
 *    count. Incoming r2 is ignored.
 * Registers: Set r2 to zero. The tail target uses r3 as cursor and r4-r7 as
 *    saved block data. ip is unused.
 * Exit: Void. Branch without link to memset, which returns to the original
 *    caller with r0 unchanged. r1-r3 are scratch.
 * Stack: No local frame. The shared fill path uses at most 16 B.
 * Flags: MOVS sets N/Z. The fill path may change NZCV. PRIMASK unchanged.
 * Why: Zero fill needs only a different pattern. A tail branch shares the
 *    alignment, bulk and tail code without saving LR.
 */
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

/* Entry: __wrap___aeabi_memset and its 4/8 aliases. AEABI order is r0
 *    destination, r1 byte count, r2 fill byte in bits 7:0. C memset puts the
 *    count last.
 * Registers: r0 stays fixed. r3 advances through the destination. r1 counts
 *    remaining bytes. r2 becomes four copies of the low byte. r4-r7 duplicate
 *    that word. ip is unused.
 * Exit: Void. Write exactly the requested bytes and return via LR. r0 unchanged,
 *    r1-r3 volatile.
 * Stack: 0 B until a full 32-byte block fits. Save and restore r4-r7 together
 *    (16 B). No calls.
 * Flags: NZCV are scratch. TST checks word alignment, CMP/BHS test unsigned size
 *    and Z terminates the byte loop. PRIMASK unchanged.
 * Why: For fewer than four bytes STRB already ignores upper bits. Otherwise at
 *    most three leading bytes align r3. Two four-word stores per iteration keep
 *    the saved register set small.
 */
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
