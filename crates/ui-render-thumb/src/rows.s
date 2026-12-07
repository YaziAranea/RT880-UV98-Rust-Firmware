.syntax unified
.thumb

.section .text.uv98_glyph_row, "ax", %progbits
.global uv98_glyph_row
.type uv98_glyph_row, %function
.thumb_func
/* Entry: uv98_glyph_row (AAPCS). r0 points to 240 RGB565 pixels, r1 is x in
 *    pixels, r2 holds bits 4..0 (left to right), r3 is scale in 0..240
 *    inclusive. Entry [sp] holds the RGB565 color in bits 15:0.
 * Registers: r0 becomes the byte cursor. r2 shifts left. On the fast path r3 becomes
 *    the color. In the scaled path r3 becomes the byte stride, r4 counts skipped
 *    columns then holds the clipped end, r5 is the row limit and ip (r12) holds
 *    the color.
 * Exit: Void. Paint only set columns. Empty bits, zero scale and x >= 240 leave
 *    the row alone. Return via LR. r0-r3 and ip are volatile.
 * Stack: Fast path 0 B. Scaled path saves and restores r4-r5 (8 B), so the color
 *    moves to [sp, #8]. No calls.
 * Flags: NZCV are scratch. LSLS puts the next pixel in C. Unsigned BHS/BHI
 *    compare offsets and limits. PRIMASK unchanged.
 * Why: At x <= 235 all five unit pixels fit. Unroll those tests and avoid a
 *    stack frame. Otherwise skip transparent columns with CLZ and clip each run
 *    once.
 */
uv98_glyph_row:
    lsls r2, #27
    beq .Lglyph_return
    cbz r3, .Lglyph_return
    cmp r1, #240
    bhs .Lglyph_return
    cmp r3, #1
    bne .Lglyph_scaled
    cmp r1, #235
    bhi .Lglyph_scaled
    add.w r0, r0, r1, lsl #1
    ldr r3, [sp]
    lsls r2, #1
    bcc .Lskip_0
    strh r3, [r0]
.Lskip_0:
    lsls r2, #1
    bcc .Lskip_1
    strh r3, [r0, #2]
.Lskip_1:
    lsls r2, #1
    bcc .Lskip_2
    strh r3, [r0, #4]
.Lskip_2:
    lsls r2, #1
    bcc .Lskip_3
    strh r3, [r0, #6]
.Lskip_3:
    lsls r2, #1
    bcc .Lskip_4
    strh r3, [r0, #8]
.Lskip_4:
.Lglyph_return:
    bx lr
.Lglyph_scaled:
    push {r4, r5}
    ldr.w ip, [sp, #8]
    add.w r5, r0, #480
    add.w r0, r0, r1, lsl #1
    lsls r3, #1
.Lglyph_column:
    /* Remaining bits are left justified. CLZ skips gaps, the final shift
     * removes the selected bit. MLA advances only across the gaps. */
    clz r4, r2
    lsl.w r2, r2, r4
    lsls r2, #1
    mla r0, r4, r3, r0
    cmp r0, r5
    bhs .Lglyph_done
    adds r4, r0, r3
    cmp r4, r5
    bls .Lglyph_fill
    mov r4, r5
.Lglyph_fill:
    strh.w ip, [r0], #2
    cmp r0, r4
    blo .Lglyph_fill
    cmp r2, #0
    bne .Lglyph_column
.Lglyph_done:
    pop {r4, r5}
    bx lr
.size uv98_glyph_row, . - uv98_glyph_row

.section .text.uv98_waterfall_row, "ax", %progbits
.global uv98_waterfall_row
.type uv98_waterfall_row, %function
.thumb_func
/* Entry: uv98_waterfall_row (AAPCS). r0 points to 216 RGB565 pixels, r1 to
 *    ceil(3 * r2 / 8) bytes of packed 3-bit samples, low bits first. r2 counts
 *    1..81 bins. r3 = ceil((216 << 16) / r2) in Q16. Entry [sp] holds a
 *    pointer to eight RGB565 colors.
 * Registers: r0/r1 advance in halfwords/bytes. r2 counts down. r4 points to
 *    colors. r5 accumulates fractional ends, r6 holds pending bits and r7 counts
 *    them. r8 is the previous integer end. ip shifts the next byte then selects
 *    a color. LR counts pixels left in this run.
 * Exit: Void. Fill exactly 216 pixels. r0-r2, ip and LR are scratch. r3 remains
 *    the step. Return via the saved PC target.
 * Stack: 24 B for r4-r8 and LR. Load the palette pointer at [sp, #24]. Restore
 *    r4-r8 and pop the saved return address into PC.
 * Flags: NZCV are scratch. Unsigned comparisons test buffered bits. Z terminates
 *    the run and bin loops. PRIMASK unchanged.
 * Why: Subtract consecutive integer ends to carry fractional error across bins.
 *    Rounding up the Q16 step adds less than 81/65536 pixel overall. The last
 *    integer end stays 216.
 */
uv98_waterfall_row:
    push {r4-r8, lr}
    ldr r4, [sp, #24]
    movs r5, #0          /* running end in Q16 */
    movs r6, #0          /* unpack buffer */
    movs r7, #0          /* bits available */
    mov.w r8, #0         /* start column */
.Lfall_bin:
    cmp r7, #3
    bhs .Lfall_have_bits
    /* With 0..2 bits left, append one byte above them. The next index
     * can straddle a byte boundary. No extra read after the final bin. */
    ldrb.w ip, [r1], #1
    lsl.w ip, ip, r7
    orrs.w r6, r6, ip
    adds r7, #8
.Lfall_have_bits:
    and.w ip, r6, #7
    lsrs r6, #3
    subs r7, #3
    ldrh.w ip, [r4, ip, lsl #1]
    adds r5, r3
    /* Width = floor(new end) - old end. Update r8 only after subtraction. */
    rsb.w lr, r8, r5, lsr #16
    lsr.w r8, r5, #16
    /* Every bin covers at least two pixels. Write the common pair directly. */
    strh.w ip, [r0], #2
    strh.w ip, [r0], #2
    subs.w lr, lr, #2
    beq .Lfall_next
.Lfall_fill:
    strh.w ip, [r0], #2
    subs.w lr, lr, #1
    bne .Lfall_fill
.Lfall_next:
    subs r2, #1
    bne .Lfall_bin
    pop {r4-r8, pc}
.size uv98_waterfall_row, . - uv98_waterfall_row

.section .text.uv98_spectrum_graph_row, "ax", %progbits
.global uv98_spectrum_graph_row
.type uv98_spectrum_graph_row, %function
.thumb_func
/* Entry: uv98_spectrum_graph_row (AAPCS). r0 is the 216-pixel base, r1 points to
 *    r2 aligned words, r3 is the plot scanline y (0..59). Entry [sp] points
 *    to three RGB565 colors in body, fresh tip, peak order.
 * Registers: r0 and r3 stay fixed. r1 advances by four and r2 counts down. r4
 *    goes from packed bar to end to remaining width. r5 holds peak, y minus tip,
 *    freshness test, then start and byte cursor. r6 is the color. LR is reused
 *    for the palette.
 * Exit: Void. Uncovered pixels stay untouched. Peak wins over fresh tip and
 *    body. r1-r2 and LR are volatile. Zero bars return directly via LR.
 * Stack: 0 B for no bars, else 16 B for r4-r6 and LR. Read the fifth argument at
 *    [sp, #16]. Pop r4-r6 and return through PC.
 * Flags: NZCV are scratch. BMI rejects negative differences. LSLS moves bit 23
 *    to N so BPL skips a stale tip. PRIMASK unchanged.
 * Why: The caller packs geometry once. Test y before computing addresses. For a
 *    visible bar, validate the exclusive end and width before the first pair of
 *    stores.
 */
uv98_spectrum_graph_row:
    cbz r2, .Lgraph_return
    push {r4-r6, lr}
    ldr.w lr, [sp, #16]
.Lgraph_bin:
    ldm r1!, {r4}
    /* Bytes low to high: x0, x1, tip (bit 7 fresh), peak. A missing tip
     * is 127 and a missing peak is 255, both outside y = 0..59. */
    lsrs r5, r4, #24
    cmp r3, r5
    beq .Lgraph_peak
    ubfx r5, r4, #16, #7
    subs r5, r3, r5
    bmi .Lgraph_next
    ldrh.w r6, [lr]
    /* Only the first two rows at or below a fresh tip use color 1. */
    cmp r5, #2
    bhs .Lgraph_fill
    lsls r5, r4, #8
    bpl .Lgraph_fill
    ldrh.w r6, [lr, #2]
.Lgraph_fill:
    uxtb r5, r4
    ubfx r4, r4, #8, #8
    cmp r4, #216
    bhi .Lgraph_next
    /* With unsigned byte coordinates, end - start - 2 fits a signed
     * word. One sign test catches reversed, empty and one-pixel runs. */
    subs r4, r4, r5
    subs r4, #2
    bmi .Lgraph_next
    add.w r5, r0, r5, lsl #1
    strh r6, [r5]
    strh r6, [r5, #2]
    cbz r4, .Lgraph_next
    adds r5, #4
.Lgraph_wide:
    strh.w r6, [r5], #2
    subs r4, #1
    bne .Lgraph_wide
.Lgraph_next:
    subs r2, #1
    bne .Lgraph_bin
    pop {r4-r6, pc}
.Lgraph_peak:
    ldrh.w r6, [lr, #4]
    b .Lgraph_fill
.Lgraph_return:
    bx lr
.size uv98_spectrum_graph_row, . - uv98_spectrum_graph_row
