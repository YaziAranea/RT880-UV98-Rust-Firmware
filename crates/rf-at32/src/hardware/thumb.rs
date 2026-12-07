// Each taken Cortex-M4 conditional branch costs at least two core cycles.
// SUBS costs one cycle and the final untaken branch one. Round up so the
// loop alone covers the required time at the qualified maximum core speed.
const CORE_UPPER_MHZ: u32 = 154;
const PHASE_US: u32 = if cfg!(feature = "rf-thumb-8us") {
    8
} else {
    10
};
const WAIT_LOOPS: u32 = (CORE_UPPER_MHZ * PHASE_US + 1).div_ceil(3);

core::arch::global_asm!(include_str!("thumb.s"), wait_loops = const WAIT_LOOPS);

extern "C" {
    pub(super) fn uv98_rf_thumb_write_byte(byte: u32, read_address: u32);
    pub(super) fn uv98_rf_thumb_read_word() -> u32;
}
