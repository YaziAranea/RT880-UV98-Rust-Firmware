"""Compare completed compact-spectrum sweeps from decoded UART JSONL."""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
from statistics import median
import sys

from capture_boot_log import FRAME_BYTES, SWEEP_A, SWEEP_B

CORE_CLOCK_HZ = 150_000_000
CYCLES_PER_MS = CORE_CLOCK_HZ // 1000
CYCLES_PER_US = CORE_CLOCK_HZ // 1_000_000
U16_MAX = 0xFFFF
U32_MAX = 0xFFFFFFFF
BOOT_MARKERS = {0x1, 0x100, 0x124, 0x300}
SWEEP_FAMILIES = {"A": SWEEP_A, "B": SWEEP_B}
SWEEP_CODES = {*SWEEP_A, *SWEEP_B}
PAIRED_ORDER = "ABBA"


@dataclass(frozen=True, order=True)
class Grid:
    start_10hz: int
    step_10hz: int
    bins: int

    @property
    def last_10hz(self):
        return self.start_10hz + self.step_10hz * (self.bins - 1)


@dataclass(frozen=True)
class Sweep:
    mode: str
    sequence: int
    grid: Grid
    elapsed_ms: int
    bus_cycles: int
    reads: int
    writes: int
    sum_raw: int
    min_raw: int
    max_raw: int
    strongest_bin: int

    def metrics(self):
        bins = self.grid.bins
        bus_us = self.bus_cycles / CYCLES_PER_US
        return {
            "elapsed_ms": self.elapsed_ms,
            "elapsed_ms_per_bin": self.elapsed_ms / bins,
            "bus_cycles": self.bus_cycles,
            "bus_us": bus_us,
            "bus_us_per_bin": bus_us / bins,
            "reads": self.reads,
            "writes": self.writes,
            "rssi_mean_raw": self.sum_raw / bins,
            "rssi_min_raw": self.min_raw,
            "rssi_max_raw": self.max_raw,
            "strongest_bin": self.strongest_bin,
        }


def is_u32(value):
    return type(value) is int and 0 <= value <= U32_MAX


def record_fields(event):
    if not isinstance(event, dict):
        raise ValueError("expected a decoded JSON object")
    if event.get("kind", "record") != "record" or event.get("checksum_valid") is not True:
        raise ValueError("decoder rejected a frame, reported a fault, or lacks a valid checksum")
    code, details = event.get("code"), event.get("details")
    if (not is_u32(code) or not isinstance(details, list) or len(details) != 3
            or not all(map(is_u32, details))):
        raise ValueError("expected a code and exactly three unsigned 32-bit words")
    offset = event.get("byte_offset")
    if "byte_offset" in event and (
        type(offset) is not int or offset < 0 or event.get("bytes", FRAME_BYTES) != FRAME_BYTES
    ):
        raise ValueError("invalid UART frame offset or length")
    return code, details, offset


def make_sweep(mode, rows):
    (start, step, packed_grid), (elapsed, cycles, packed_operations), (total, bounds, peak) = rows
    grid = Grid(start, step, packed_grid >> 24)
    sequence = packed_grid & 0xFFFFFF
    if not (1 <= grid.bins <= 81 and start > 0 and step > 0 and grid.last_10hz <= U32_MAX):
        raise ValueError("invalid or overflowing sweep grid")
    if sequence == 0:
        raise ValueError("zero or wrapped sweep sequence")
    reads, writes = packed_operations >> 16, packed_operations & U16_MAX
    if not (0 < elapsed < U16_MAX and 0 < cycles < U32_MAX
            and 0 < reads < U16_MAX and 0 < writes < U16_MAX):
        raise ValueError("zero or overflowing timing or operation count")
    # Integer millisecond timestamps can understate the elapsed time by one tick.
    if cycles > (elapsed + 1) * CYCLES_PER_MS:
        raise ValueError("bus cycles exceed the elapsed time at 150 MHz")

    low, high = bounds >> 16, bounds & U16_MAX
    strongest, fresh = peak >> 16, peak & U16_MAX
    if fresh != grid.bins or strongest >= fresh or not 0 <= low <= high <= 511:
        raise ValueError("invalid or incomplete fresh RSSI samples")
    if (fresh == 1 and low != high) or not (
        low * (fresh - 1) + high <= total <= high * (fresh - 1) + low
    ):
        raise ValueError("RSSI sum conflicts with count and extrema")
    return Sweep(mode, sequence, grid, elapsed, cycles, reads, writes,
                 total, low, high, strongest)


def unique_json_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON field")
        result[key] = value
    return result


def read_sweeps(path, source):
    sweeps = []
    boot_markers = set()
    previous_offset = None
    mode = None
    rows = []
    with path.open(encoding="utf-8-sig") as stream:
        for line_number, line in enumerate(stream, 1):
            try:
                event = json.loads(line, object_pairs_hook=unique_json_object)
                code, details, offset = record_fields(event)
                if (0xE000 <= code <= 0xEFFF or 0xE0000000 <= code <= 0xEFFFFFFF
                        or 0x1F000000 <= code <= 0x1F000007 or code in (0x173, 0x17C)):
                    raise ValueError(f"fault record 0x{code:08X}")
                if code in BOOT_MARKERS:
                    if sweeps or code in boot_markers:
                        raise ValueError("boot marker indicates a reset or concatenated captures")
                    boot_markers.add(code)
                if line_number > 1:
                    if (previous_offset is None) != (offset is None):
                        raise ValueError("inconsistent UART offsets")
                    if offset is not None:
                        minimum = previous_offset + FRAME_BYTES
                        if offset < minimum or (rows and offset != minimum):
                            raise ValueError("duplicated or nonconsecutive UART sweep fragments")
                previous_offset = offset
                if rows:
                    if code != SWEEP_FAMILIES[mode][len(rows)]:
                        raise ValueError("missing, reordered or duplicated sweep fragment")
                    rows.append(details)
                    if len(rows) == 3:
                        sweep = make_sweep(mode, rows)
                        if sweeps and sweep.sequence <= sweeps[-1].sequence:
                            raise ValueError("duplicate, decreasing or reset sweep sequence")
                        sweeps.append(sweep)
                        rows.clear()
                elif code in SWEEP_CODES:
                    if code not in (SWEEP_A[0], SWEEP_B[0]):
                        raise ValueError("orphan sweep fragment")
                    mode = "A" if code == SWEEP_A[0] else "B"
                    rows.append(details)
            except ValueError as error:
                raise ValueError(f"{source}, line {line_number}: {error}") from error
    if rows:
        raise ValueError(f"{source}: incomplete sweep at end of file")
    if not sweeps:
        raise ValueError(f"{source}: no completed sweeps")
    return sweeps


def range_summary(values):
    return {"median": median(values), "min": min(values), "max": max(values)}


def summarize(sweeps, include_frequencies):
    metrics_by_pass = [sweep.metrics() for sweep in sweeps]
    summary = {"pass_count": len(sweeps)}
    summary.update({
        name: range_summary([metrics[name] for metrics in metrics_by_pass])
        for name in metrics_by_pass[0]
    })
    bins = Counter(sweep.strongest_bin for sweep in sweeps)
    summary["strongest_bin_counts"] = [
        {"bin": index, "count": count} for index, count in sorted(bins.items())
    ]
    if include_frequencies:
        grid = sweeps[0].grid
        for peak in summary["strongest_bin_counts"]:
            peak["frequency_10hz"] = grid.start_10hz + peak["bin"] * grid.step_10hz
    return summary


def group_by_grid(sweeps):
    grids = defaultdict(list)
    for sweep in sweeps:
        grids[sweep.grid].append(sweep)
    return grids


def paired_block(block):
    return [sweep for sweep in block if sweep.mode == "A"], [
        sweep for sweep in block if sweep.mode == "B"
    ]


def complete_blocks(sweeps):
    by_block = defaultdict(list)
    for sweep in sweeps:
        if sweep.mode != PAIRED_ORDER[(sweep.sequence - 1) % len(PAIRED_ORDER)]:
            raise ValueError("mode does not match the ABBA sequence")
        by_block[(sweep.sequence - 1) // len(PAIRED_ORDER)].append(sweep)
    grids = defaultdict(list)
    for block in by_block.values():
        if len(block) == len(PAIRED_ORDER) and len({sweep.grid for sweep in block}) == 1:
            grids[block[0].grid].append(paired_block(block))
    return grids


def compare_separate(reference, candidate, include_frequencies=False):
    baseline = read_sweeps(reference, "R63")
    updated = read_sweeps(candidate, "R64")
    if any(len({sweep.mode for sweep in source}) != 1 for source in (baseline, updated)):
        raise ValueError("mixed sweep modes require --paired")
    baseline_grids, updated_grids = group_by_grid(baseline), group_by_grid(updated)
    if baseline_grids.keys() != updated_grids.keys():
        raise ValueError("captures have unmatched sweep grids")
    groups = [
        compare_grid(grid, baseline_grids[grid], updated_grids[grid], include_frequencies)
        for grid in sorted(baseline_grids)
    ]
    return build_report("separate_captures", groups)


def compare_paired(path, include_frequencies=False):
    return compare_paired_sweeps(read_sweeps(path, "paired capture"), include_frequencies)


def compare_paired_sweeps(sweeps, include_frequencies=False):
    grids = group_by_grid(sweeps)
    blocks_by_grid = complete_blocks(sweeps)
    if blocks_by_grid.keys() != grids.keys():
        raise ValueError("at least one grid has no complete matching ABBA block")
    groups = []
    for grid, blocks in sorted(blocks_by_grid.items()):
        baseline = [sweep for block in blocks for sweep in block[0]]
        updated = [sweep for block in blocks for sweep in block[1]]
        group = compare_grid(grid, baseline, updated, include_frequencies)
        group["complete_abba_blocks"] = len(blocks)
        starts = [a[0].sequence for a, _ in blocks]
        group["consecutive_abba_blocks"] = all(
            y == x + len(PAIRED_ORDER) for x, y in zip(starts, starts[1:])
        )
        seen = Counter(sweep.mode for sweep in grids[grid])
        group["excluded_pass_counts"] = {"A": seen["A"] - len(baseline),
                                         "B": seen["B"] - len(updated)}
        deltas = [
            compare_grid(grid, a, b, False)["median_delta_candidate_minus_reference"]
            for a, b in blocks
        ]
        group["paired_block_delta_candidate_minus_reference"] = {
            name: range_summary([delta[name] for delta in deltas]) for name in deltas[0]
        }
        groups.append(group)
    return build_report("interleaved_abba", groups)


def compare_grid(grid, reference, candidate, include_frequencies):
    a, b = summarize(reference, include_frequencies), summarize(candidate, include_frequencies)
    layout = {"bins": grid.bins}
    if include_frequencies:
        layout.update(start_10hz=grid.start_10hz, step_10hz=grid.step_10hz,
                      last_10hz=grid.last_10hz)
    return {
        "grid": layout,
        "reference": a,
        "candidate": b,
        "median_delta_candidate_minus_reference": {
            name: b[name]["median"] - a[name]["median"]
            for name in reference[0].metrics()
        },
    }


def build_report(comparison, groups):
    return {
        "schema": 1,
        "comparison": comparison,
        "reference": "R63" if comparison == "separate_captures" else "A",
        "candidate": "R64" if comparison == "separate_captures" else "B",
        "core_clock_hz_assumed": CORE_CLOCK_HZ,
        "grids": groups,
        "limitations": [
            "Only recorded complete sweeps are included. Paired estimates use complete ABBA blocks.",
            "Elapsed time uses firmware millisecond ticks. Bus time uses DWT cycles at nominal 150 MHz.",
            "RSSI values and peak bins describe the captured RF conditions in raw units.",
            "These summaries cannot establish calibrated dBm, receiver sensitivity or RF equivalence.",
        ],
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", nargs="*", type=Path, metavar="CAPTURE",
                        help="R63 then R64 decoded JSONL files")
    parser.add_argument("--paired", type=Path, metavar="CAPTURE",
                        help="one decoded JSONL file with interleaved ABBA sweeps")
    parser.add_argument("--include-frequencies", action="store_true",
                        help="include exact grid and peak frequencies in the report")
    parser.add_argument("--output", type=Path, help="write to a new JSON file instead of stdout")
    args = parser.parse_args(argv)
    if args.paired is not None and args.captures or args.paired is None and len(args.captures) != 2:
        parser.error("provide either R63 and R64 JSONL files or --paired CAPTURE")
    try:
        if args.paired is not None:
            report = compare_paired(args.paired, args.include_frequencies)
        else:
            report = compare_separate(*args.captures, include_frequencies=args.include_frequencies)
        rendered = json.dumps(report, indent=2, allow_nan=False) + "\n"
        if args.output is None:
            print(rendered, end="")
        else:
            with args.output.open("x", encoding="utf-8") as stream:
                stream.write(rendered)
    except (ValueError, OSError) as error:
        print(f"Comparison failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
