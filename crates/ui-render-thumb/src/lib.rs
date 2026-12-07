//! Entry points for display kernels on ARMv7E-M.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(all(target_arch = "arm", target_os = "none"))]

core::arch::global_asm!(include_str!("rows.s"), options(raw));

extern "C" {
    fn uv98_glyph_row(row: *mut u16, origin: usize, bits: u32, scale: usize, color: u32);
    fn uv98_waterfall_row(
        row: *mut u16,
        levels: *const u8,
        bins: usize,
        step: usize,
        palette: *const u16,
    );
    fn uv98_spectrum_graph_row(
        row: *mut u16,
        bars: *const u32,
        bins: usize,
        y: u32,
        palette: *const u16,
    );
}

/// Paint a 5-bit glyph row with transparent gaps and clip to the display edge.
#[inline]
pub fn draw_glyph(row: &mut [u16; 240], origin: usize, bits: u8, scale: usize, color: u16) {
    // SAFETY: the array has 240 aligned halfwords. The kernel rejects origins
    // outside that array and clips each selected run. Larger scales produce the
    // same pixels at every in-bounds origin because the first column fills all
    // remaining pixels and later columns begin outside the row.
    unsafe {
        uv98_glyph_row(
            row.as_mut_ptr(),
            origin,
            u32::from(bits),
            scale.min(row.len()),
            u32::from(color),
        )
    }
}

/// Paint 216 graph pixels from up to 81 three-bit bins, low bit first.
#[inline]
pub fn draw_waterfall(row: &mut [u16; 216], levels: &[u8; 32], bins: u8, palette: &[u16; 8]) {
    let bins = usize::from(bins);
    if !(1..=81).contains(&bins) {
        return;
    }
    let step = (216usize << 16).div_ceil(bins);
    // SAFETY: bins <= 81 requires at most 31 bytes. The masked index
    // fits the palette. The Q16 step writes exactly 216 pixels overall,
    // with at least two per bin. The destination is halfword aligned.
    unsafe {
        uv98_waterfall_row(
            row.as_mut_ptr(),
            levels.as_ptr(),
            bins,
            step,
            palette.as_ptr(),
        )
    }
}

/// Paint the precomputed bar runs that intersect a graph row. In each word
/// the bytes from low to high hold the start, exclusive end, the relative
/// tip row (127 for absent, high bit for fresh), and the relative peak row
/// (255 for absent). Palette order is body, fresh tip, peak.
#[inline]
pub fn draw_spectrum_graph(row: &mut [u16; 216], bars: &[u32], y: u8, palette: &[u16; 3]) {
    // SAFETY: row, word-aligned bars and palette are valid arrays. The kernel
    // checks each selected run's end and length before storing its pixels.
    unsafe {
        uv98_spectrum_graph_row(
            row.as_mut_ptr(),
            bars.as_ptr(),
            bars.len(),
            u32::from(y),
            palette.as_ptr(),
        )
    }
}
