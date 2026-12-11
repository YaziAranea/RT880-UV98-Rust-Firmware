# Ported from RT880-UV98-Rust-Firmware r64-field-menu, MIT; see LICENSE.
"""Strict, offline ABBA acceptance from decoded UART records."""
from compare_sweeps import PAIRED_ORDER, compare_paired, read_sweeps_events

REQUIRED_BLOCKS = 3
EXPECTED_OPERATIONS_PER_BIN = {"reads": 11, "writes": 7}


def verify_run(events):
    comparison = compare_paired(read_sweeps_events(events, "paired capture"))
    if len(comparison["grids"]) != 1:
        raise ValueError("expected exactly one sweep grid")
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

    expected_starts = list(range(1, REQUIRED_BLOCKS * len(PAIRED_ORDER) + 1, len(PAIRED_ORDER)))
    if grid["abba_block_starts"] != expected_starts:
        raise ValueError("expected sweep passes 1–12, starting at the first sweep")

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
            raise ValueError(f"both arms measured {operations_per_bin[name]:g} {name} per bin; "
                             f"expected {expected}. Use compare_sweeps.py for exploration.")

    delta = grid["median_delta_candidate_minus_reference"]
    paired = grid["paired_block_delta_candidate_minus_reference"]
    pooled_rssi = delta["rssi_mean_raw"]
    paired_rssi = paired["rssi_mean_raw"]["median"]
    if (pooled_rssi < 0 < paired_rssi) or (paired_rssi < 0 < pooled_rssi):
        warnings.append("Pooled and paired RSSI deltas have opposite signs. "
                        "The capture does not establish a direction of change.")
    metrics = {
        "elapsed_ms": {"A": a["elapsed_ms"]["median"], "B": b["elapsed_ms"]["median"],
                       "delta_percent": 100 * delta["elapsed_ms"] / a["elapsed_ms"]["median"]},
        "bus_us": {"A": a["bus_us"]["median"], "B": b["bus_us"]["median"],
                   "delta_percent": 100 * delta["bus_us"] / a["bus_us"]["median"]},
        "rssi_mean_delta_raw": pooled_rssi,
        "rssi_mean_paired_block_delta_raw": paired_rssi,
        "rssi_max_delta_raw": delta["rssi_max_raw"],
        "operations_per_bin": operations_per_bin,
    }
    return {"status": "verified", "complete_abba_blocks": REQUIRED_BLOCKS, "metrics": metrics,
            "warnings": warnings, "comparison": comparison}

