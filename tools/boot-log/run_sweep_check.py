"""Decode or passively capture one diagnostic ABBA run, then check its 12 sweeps."""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

import capture_boot_log as uart
from compare_sweeps import PAIRED_ORDER, compare_paired_sweeps, read_sweeps

REQUIRED_BLOCKS = 3
REQUIRED_SEQUENCES = tuple(range(1, REQUIRED_BLOCKS * len(PAIRED_ORDER) + 1))
EXPECTED_OPERATIONS_PER_BIN = {"reads": 11, "writes": 7}
REPORT_NAME = "sweep-check.json"


class SweepSequenceError(ValueError):
    def __init__(self, sequence):
        self.sequence = sequence
        super().__init__(
            f"expected consecutive sweep IDs {REQUIRED_SEQUENCES[0]}-{REQUIRED_SEQUENCES[-1]} "
            f"(observed first {sequence['first']}, last {sequence['last']}, "
            f"count {sequence['count']}; missing {sequence['missing']}; "
            f"unexpected {sequence['unexpected']})"
        )


def verify_run(records_path):
    sweeps = read_sweeps(records_path, "paired capture")
    observed = tuple(sweep.sequence for sweep in sweeps)
    sequence = {"first": observed[0], "last": observed[-1], "count": len(observed),
                "missing": sorted(set(REQUIRED_SEQUENCES) - set(observed)),
                "unexpected": sorted(set(observed) - set(REQUIRED_SEQUENCES))}
    if observed != REQUIRED_SEQUENCES:
        raise SweepSequenceError(sequence)
    if len({sweep.grid for sweep in sweeps}) != 1:
        raise ValueError("expected exactly one sweep grid")
    comparison = compare_paired_sweeps(sweeps)
    grid, = comparison["grids"]
    a, b = grid["reference"], grid["candidate"]
    if grid["complete_abba_blocks"] != REQUIRED_BLOCKS or any(grid["excluded_pass_counts"].values()):
        raise ValueError(
            f"expected {REQUIRED_BLOCKS} complete ABBA blocks with no excluded passes "
            f"(observed {grid['complete_abba_blocks']} blocks and "
            f"{sum(grid['excluded_pass_counts'].values())} excluded passes)"
        )

    if not grid["consecutive_abba_blocks"]:
        raise ValueError("expected consecutive ABBA blocks without gaps")

    warnings = []
    operations_per_bin = {}
    bins = grid["grid"]["bins"]
    for name, expected in EXPECTED_OPERATIONS_PER_BIN.items():
        if a[name]["min"] != b[name]["min"] or a[name]["max"] != b[name]["max"]:
            raise ValueError(f"{name} differ between arms (A {a[name]['min']}–{a[name]['max']}, "
                             f"B {b[name]['min']}–{b[name]['max']} per sweep)")
        if a[name]["min"] != a[name]["max"]:
            raise ValueError(f"{name} vary across passes")
        operations_per_bin[name] = a[name]["min"] / bins
        if operations_per_bin[name] != expected:
            warnings.append(f"Both arms measured {operations_per_bin[name]:g} {name} per bin. "
                            f"The baseline expectation is {expected}.")

    delta = grid["median_delta_candidate_minus_reference"]
    metrics = {
        "elapsed_ms": {"A": a["elapsed_ms"]["median"], "B": b["elapsed_ms"]["median"],
                       "delta_percent": 100 * delta["elapsed_ms"] / a["elapsed_ms"]["median"]},
        "bus_us": {"A": a["bus_us"]["median"], "B": b["bus_us"]["median"],
                   "delta_percent": 100 * delta["bus_us"] / a["bus_us"]["median"]},
        "rssi_mean_delta_raw": delta["rssi_mean_raw"],
        "rssi_max_delta_raw": delta["rssi_max_raw"],
        "operations_per_bin": operations_per_bin,
    }
    return {"status": "verified", "sequence": sequence,
            "complete_abba_blocks": REQUIRED_BLOCKS, "metrics": metrics,
            "warnings": warnings, "comparison": comparison}


def run(output, *, source=None, port=None, duration=uart.MAX_DURATION_SECONDS):
    if (source is None) == (port is None):
        raise ValueError("supply either a saved raw capture or an explicit RX-only port")

    if source is not None:
        mode = "offline_decode"
        manifest = uart.decode_file(source, output)
        expected_status = "decoded"
    else:
        mode = "passive_listen"

        def announce(event):
            if event.startswith("LISTENING "):
                print(f"Listening on {port} (RX only) for {duration:g}s. "
                      "Open spectrum and keep it open until capture ends.", flush=True)

        manifest = uart.capture(port, output, duration, announce=announce)
        expected_status = "capture_complete"

    try:
        if manifest["status"] != expected_status:
            raise ValueError(f"capture ended with status {manifest['status']}")
        result = verify_run(output / "records.jsonl")
    except SweepSequenceError as error:
        result = {"status": "failed", "reason": "unexpected_sweep_sequence",
                  "sequence": error.sequence, "error": str(error)}
    except (ValueError, OSError) as error:
        result = {"status": "failed", "error": str(error)}
    report = {"schema": 1, "mode": mode, **result}
    uart.write_json_new(output / REPORT_NAME, report)
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--decode", type=Path, metavar="RX.BIN", help="decode saved UART bytes offline")
    mode.add_argument("--listen", action="store_true", help="explicitly request passive UART capture")
    parser.add_argument("--port", choices=uart.ALLOWED_PORTS, help="explicit CH340 port for --listen")
    parser.add_argument("--duration", type=float, default=uart.MAX_DURATION_SECONDS,
                        help="duration of passive capture in seconds (default %(default)g)")
    parser.add_argument("--output", type=Path, required=True, help="new capture and report directory")
    args = parser.parse_args(argv)
    if args.listen != (args.port is not None):
        parser.error("--listen requires an explicit --port. Use --decode without --port.")
    try:
        result = run(args.output, source=args.decode, port=args.port, duration=args.duration)
    except KeyboardInterrupt:
        print("Sweep check interrupted.", file=sys.stderr)
        return 130
    except (ValueError, OSError) as error:
        print(f"Sweep check failed: {error}", file=sys.stderr)
        return 1
    if result["status"] != "verified":
        print(f"Sweep check failed: {result['error']}", file=sys.stderr)
        return 1

    metrics = result["metrics"]
    elapsed, bus = metrics["elapsed_ms"], metrics["bus_us"]
    sequence = result["sequence"]
    print(f"{result['complete_abba_blocks']} ABBA blocks, sweep IDs "
          f"{sequence['first']}-{sequence['last']}. Sweep {elapsed['A']:g} → {elapsed['B']:g} ms "
          f"({elapsed['delta_percent']:+.2f}%). "
          f"Bus {bus['A']:g} → {bus['B']:g} µs ({bus['delta_percent']:+.2f}%). "
          f"Mean RSSI {metrics['rssi_mean_delta_raw']:+.2f} raw.")
    for warning in result["warnings"]:
        print(f"Warning: {warning}", file=sys.stderr)
    print(args.output / REPORT_NAME)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
