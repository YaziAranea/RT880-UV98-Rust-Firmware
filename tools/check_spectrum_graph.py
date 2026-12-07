"""Compare linked Thumb-2 graph bars with the R62 Rust loop on Cortex-M4.

Instruction counts exclude graph background, LCD transport and other UI work.
The reference and preparation loops are standalone Rust equivalents at -O2.
"""

import argparse
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory

from check_ui_render_thumb import (
    INITIAL, LEVELS, LINKER_SCRIPT, OUTPUT, PALETTE, Probe, report,
)

WIDTH = 216
MAX_BINS = 81
TOP = 116
ROWS = 60
COLORS = (0xfce0, 0x4e9f, 0xfde7)
REFERENCE = "baseline_spectrum_graph"
KERNEL = "uv98_spectrum_graph_row"
PREPARE = "prepare_spectrum_graph"
COUNTS = (1, 5, 11, 21, 41, 81)


def pack_bits(bits):
    return sum(int(value) << bin for bin, value in enumerate(bits)).to_bytes(11, "little")


def snapshot(count, scenario):
    latest = [(112 + (bin * 39) % 83) if bin < count else 0 for bin in range(MAX_BINS)]
    peaks = [raw + bin % 5 * 11 for bin, raw in enumerate(latest)]
    if scenario == "mixed":
        valid = [(bin % 7) < 5 and bin < count for bin in range(MAX_BINS)]
        peak_valid = [(bin % 9) < 7 and bin < count for bin in range(MAX_BINS)]
        fresh = [(bin % 4) < 2 and valid[bin] for bin in range(MAX_BINS)]
        display_floor = 122
    else:
        valid = [scenario == "dense" and bin < count for bin in range(MAX_BINS)]
        peak_valid = valid
        fresh = valid
        display_floor = None

    fallback = min((raw for raw, set_ in zip(latest, valid) if set_), default=0)
    floor = min(max(fallback - 8, 0), 447) if display_floor is None else display_floor

    def y(raw):
        return ROWS - 1 - min(max(raw - floor, 0), 64) * (ROWS - 1) // 64

    runs = []
    for bin in range(count):
        start = bin * WIDTH // count
        next_ = (bin + 1) * WIDTH // count
        end = next_ - int(next_ - start >= 3)
        tip = y(latest[bin]) | (0x80 if fresh[bin] else 0) if valid[bin] else 127
        peak = y(peaks[bin]) if peak_valid[bin] else 255
        runs.append((start, end, tip, peak))
    plot = struct.pack(
        "<81H81H11s11s11sxHH", *latest, *peaks, pack_bits(valid), pack_bits(fresh),
        pack_bits(peak_valid), int(display_floor is not None), display_floor or 0,
    )
    return plot, runs


def expected_row(runs, row):
    pixels = list(struct.unpack("<240H", INITIAL))
    for start, end, tip, peak in runs:
        level = tip & 127
        if row == peak:
            ink = COLORS[2]
        elif row >= level:
            ink = COLORS[int(bool(tip & 128) and row - level < 2)]
        else:
            continue
        pixels[start:end] = [ink] * (end - start)
    return struct.pack("<240H", *pixels)


def compare(reference, candidate):
    candidate.cpu.mem_write(PALETTE, struct.pack("<3H", *COLORS))
    all_rows = []
    prepare_total = 0
    for count in COUNTS:
        group = []
        prepare_costs = []
        for scenario in ("empty", "mixed", "dense"):
            plot, runs = snapshot(count, scenario)
            bars = bytes(value for run in runs for value in run)
            reference.cpu.mem_write(LEVELS, plot)
            candidate.cpu.mem_write(LEVELS, bars)
            prepare_costs.append(reference.run(
                PREPARE, (OUTPUT, LEVELS, count, 0), 0, bars + INITIAL[len(bars):],
                len(bars), level_bytes=len(plot),
            ))
            for row in range(ROWS):
                expected = expected_row(runs, row)
                baseline = reference.run(
                    REFERENCE, (OUTPUT, LEVELS, count, TOP + row), 0,
                    expected, WIDTH * 2, level_bytes=len(plot),
                )
                thumb = candidate.run(
                    KERNEL, (OUTPUT, LEVELS, count, row), PALETTE,
                    expected, WIDTH * 2, level_bytes=len(bars),
                )
                group.append((baseline, thumb))
        all_rows.extend(group)
        prepare_cost = sum(prepare_costs)
        prepare_total += prepare_cost
        before, after = (sum(samples) for samples in zip(*group))
        print(f"  {count:2} bins, {len(group)} rows: {before} -> {after} instructions; "
              f"three preparations {prepare_cost}; with preparation {after + prepare_cost}")
    report("spectrum bars", reference, REFERENCE, candidate, KERNEL, all_rows)
    before, after = (sum(samples) for samples in zip(*all_rows))
    print(f"  including one preparation per snapshot: {before} -> {after + prepare_total} "
          f"instructions ({((after + prepare_total) / before - 1) * 100:+.1f}%)")


def check_bounds(candidate):
    for start, end in ((0, 0), (1, 0), (0, 1), (215, 216), (216, 218),
                       (254, 255), (0, 217), (0, 255), (255, 216)):
        for tip, peak in ((0x80, 255), (127, 0)):
            candidate.cpu.mem_write(LEVELS, bytes((start, end, tip, peak)))
            candidate.run(KERNEL, (OUTPUT, LEVELS, 1, 0), PALETTE, INITIAL, 0, level_bytes=4)
    candidate.run(KERNEL, (OUTPUT, LEVELS, 0, 0), PALETTE, INITIAL, 0, level_bytes=0)
    valid = [(214, 216, 0x80, 255)]
    candidate.cpu.mem_write(LEVELS, bytes(valid[0]))
    candidate.run(KERNEL, (OUTPUT, LEVELS, 1, 0), PALETTE,
                  expected_row(valid, 0), WIDTH * 2, level_bytes=4)
    print("  bounds and AAPCS: 20 empty, malformed and edge-run cases")


def build_harness(temp, rustc):
    source = temp / "spectrum-graph.rs"
    script = temp / "spectrum-graph.ld"
    output = temp / "spectrum-graph.elf"
    source.write_text(HARNESS, encoding="utf-8")
    script.write_text(LINKER_SCRIPT, encoding="utf-8")
    # Unicorn's instruction hooks mishandle IT blocks containing a branch.
    subprocess.run([rustc, "--edition", "2021", "--target", "thumbv7em-none-eabi",
                    "-C", "opt-level=2", "-C", "panic=abort", "-C", "llvm-args=-arm-restrict-it",
                    "-C", f"link-arg=-T{script}", "-C", "link-arg=--no-gc-sections",
                    str(source), "-o", str(output)], check=True, cwd=temp)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path, help="linked firmware ELF with the graph kernel")
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="uv98-spectrum-graph-") as path:
        reference = Probe(build_harness(Path(path), args.rustc))
        candidate = Probe(args.candidate)
        compare(reference, candidate)
        check_bounds(candidate)


HARNESS = r'''
#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! { loop {} }

#[no_mangle]
pub extern "C" fn start() {}

const BINS: usize = 81;
const WIDTH: usize = 216;
const TOP: u16 = 116;
const BOTTOM: u16 = 175;

#[repr(C)]
pub struct Plot {
    latest: [u16; BINS],
    peaks: [u16; BINS],
    valid: [u8; 11],
    fresh: [u8; 11],
    peak_valid: [u8; 11],
    has_display_floor: u16,
    display_floor: u16,
}

fn bit(map: &[u8; 11], index: usize) -> bool {
    map[index / 8] & (1 << (index % 8)) != 0
}

fn floor(plot: &Plot) -> u16 {
    if plot.has_display_floor != 0 {
        return plot.display_floor;
    }
    let mut range: Option<(u16, u16)> = None;
    for index in 0..BINS {
        if bit(&plot.valid, index) {
            let value = plot.latest[index];
            range = Some(match range {
                None => (value, value),
                Some((low, high)) => (low.min(value), high.max(value)),
            });
        }
    }
    range.map_or(0, |(low, _)| low.saturating_sub(8).min(447))
}

fn y(raw: u16, low: u16) -> u16 {
    let level = raw.saturating_sub(low).min(64);
    BOTTOM - ((u32::from(level) * u32::from(BOTTOM - TOP)) / 64) as u16
}

#[no_mangle]
pub extern "C" fn baseline_spectrum_graph(
    out: &mut [u16; WIDTH], plot: &Plot, bins: usize, row: u16,
) {
    let low = floor(plot);
    let step = (WIDTH << 16).div_ceil(bins);
    let mut next = 0;
    for index in 0..bins {
        let x = next;
        next = ((index + 1) * step) >> 16;
        let end = next - usize::from(next - x >= 3);
        if bit(&plot.valid, index) {
            let tip = y(plot.latest[index], low);
            if row >= tip {
                let ink = if row < tip + 2 && bit(&plot.fresh, index) { 0x4e9f } else { 0xfce0 };
                out[x..end].fill(ink);
            }
        }
        if bit(&plot.peak_valid, index) && row == y(plot.peaks[index], low) {
            out[x..end].fill(0xfde7);
        }
    }
}

#[no_mangle]
pub extern "C" fn prepare_spectrum_graph(out: &mut [u32; BINS], plot: &Plot, bins: usize) {
    if !(1..=BINS).contains(&bins) {
        return;
    }
    let low = floor(plot);
    let step = (WIDTH << 16).div_ceil(bins);
    let mut start = 0;
    for (index, bar) in out[..bins].iter_mut().enumerate() {
        let next = ((index + 1) * step) >> 16;
        let end = next - usize::from(next - start >= 3);
        let sentinel = BOTTOM + 1;
        let (tip, accent_end) = if bit(&plot.valid, index) {
            let tip = y(plot.latest[index], low);
            (tip, (tip + 2 * u16::from(bit(&plot.fresh, index))).min(sentinel))
        } else { (sentinel, sentinel) };
        let peak = if bit(&plot.peak_valid, index) {
            y(plot.peaks[index], low)
        } else { sentinel };
        let tip = if tip == sentinel { 127 }
                  else { ((tip - TOP) as u8) | (u8::from(accent_end > tip) << 7) };
        let peak = if peak == sentinel { u8::MAX } else { (peak - TOP) as u8 };
        *bar = u32::from_le_bytes([start as u8, end as u8, tip, peak]);
        start = next;
    }
}
'''


if __name__ == "__main__":
    main()
