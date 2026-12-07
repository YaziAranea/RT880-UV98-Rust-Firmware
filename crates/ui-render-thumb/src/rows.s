.syntax unified
.thumb

.section .text.uv98_glyph_row, "ax", %progbits
.global uv98_glyph_row
.type uv98_glyph_row, %function
.thumb_func
/* r0 = row, r1 = origin, r2 = glyph bits (left pixel in bit 4),
 * r3 = scale (0..=240), [sp] = RGB565 color.
 * Clip once per run to the end of the 240-pixel row. */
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
/* r0 = 216-pixel graph, r1 = packed levels, r2 = bin count (1..=81),
 * r3 = ceil((216 << 16) / count), [sp] = eight RGB565 colors.
 * Consume bits from successive bytes, low bit first. The maximum write is
 * bin_count * step >> 16 == 216, with at least two pixels per bin. */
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
/* r0 = 216-pixel graph row, r1 = aligned packed bars, r2 = bin count,
 * r3 = relative y (0..59), [sp] = palette (body, fresh tip, peak).
 * Each word holds [start, exclusive end, tip + fresh flag, peak].
 * Start and end are in pixels from r0. Reject out-of-bounds runs and
 * runs shorter than two pixels before storing. */
uv98_spectrum_graph_row:
    cbz r2, .Lgraph_return
    push {r4-r6, lr}
    ldr.w lr, [sp, #16]
.Lgraph_bin:
    ldm r1!, {r4}
    lsrs r5, r4, #24
    cmp r3, r5
    beq .Lgraph_peak
    ubfx r5, r4, #16, #7
    subs r5, r3, r5
    bmi .Lgraph_next
    ldrh.w r6, [lr]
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
