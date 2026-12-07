"""Offline tests using the same frame decoder as captured UART records."""
from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest

from capture_boot_log import SWEEP_A, SWEEP_B, StreamDecoder, parse_frame
import compare_sweeps as compare
from test_capture_boot_log import frame

FREQUENCY = 12_345_678


def sweep(sequence=1, *, codes=SWEEP_A, start=FREQUENCY, step=1250, bins=3,
          elapsed=30, cycles=450_000, reads=6, writes=9, total=90, low=10,
          high=50, strongest=1, fresh=3):
    words = (
        (start, step, (bins << 24) | sequence),
        (elapsed, cycles, (reads << 16) | writes),
        (total, (low << 16) | high, (strongest << 16) | fresh),
    )
    return [frame(code, *payload) for code, payload in zip(codes, words)]


def abba(first, **changes):
    return [
        fragment
        for index, codes in enumerate((SWEEP_A, SWEEP_B, SWEEP_B, SWEEP_A))
        for fragment in sweep(first + index, codes=codes, **changes)
    ]


class CompareTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write_events(self, name, events):
        path = self.root / name
        path.write_text("".join(json.dumps(event) + "\n" for event in events), encoding="utf-8")
        return path

    def write_capture(self, name, frames):
        decoder = StreamDecoder()
        return self.write_events(name, decoder.feed(b"".join(frames), 10) + decoder.finish())

    def test_compares_real_decoded_captures_without_exposing_frequencies(self):
        a = self.write_capture("a.jsonl", [frame(0x300), frame(0x100), frame(0x124)] +
                               sweep(elapsed=30) + [frame(0x131)] +
                               sweep(3, elapsed=36, cycles=600_000, strongest=2))
        b = self.write_capture("b.jsonl",
                               sweep(2, elapsed=21, cycles=300_000, strongest=1, total=85))

        report = compare.compare_separate(a, b)
        grid, = report["grids"]
        self.assertEqual(grid["grid"], {"bins": 3})
        self.assertEqual(grid["reference"]["pass_count"], 2)
        self.assertEqual(grid["candidate"]["pass_count"], 1)
        self.assertEqual(grid["reference"]["elapsed_ms"], {"median": 33, "min": 30, "max": 36})
        self.assertEqual(grid["reference"]["elapsed_ms_per_bin"]["median"], 11)
        self.assertEqual(grid["reference"]["bus_us"]["median"], 3500)
        self.assertEqual(grid["reference"]["strongest_bin_counts"],
                         [{"bin": 1, "count": 1}, {"bin": 2, "count": 1}])
        self.assertEqual(grid["candidate"]["rssi_mean_raw"]["median"], 85 / 3)
        self.assertEqual(grid["median_delta_candidate_minus_reference"]["elapsed_ms"], -12)
        self.assertNotIn(str(FREQUENCY), json.dumps(report))
        self.assertNotIn("frequency_10hz", json.dumps(report))
        enabled, = compare.compare_separate(a, b, include_frequencies=True)["grids"]
        self.assertEqual(enabled["grid"]["start_10hz"], FREQUENCY)
        self.assertEqual(enabled["candidate"]["strongest_bin_counts"][0]["frequency_10hz"],
                         FREQUENCY + 1250)

    def test_multiple_matched_grids_and_unmatched_grid(self):
        a = self.write_capture("a", sweep() + sweep(2, start=11_222_333))
        b = self.write_capture("b", sweep(start=11_222_333) + sweep(2, codes=SWEEP_A))
        self.assertEqual(len(compare.compare_separate(a, b)["grids"]), 2)
        c = self.write_capture("c", sweep() + sweep(2, step=2500))
        with self.assertRaisesRegex(ValueError, "unmatched"):
            compare.compare_separate(a, c)

    def test_supports_b_codes_and_records_emitted_directly_by_parse_frame(self):
        a = self.write_events("a", map(parse_frame, sweep()))
        b = self.write_events("b", map(parse_frame, sweep(codes=SWEEP_B)))
        self.assertEqual(compare.compare_separate(a, b)["grids"][0]["candidate"]["pass_count"], 1)
        mixed = self.write_capture("mixed", sweep() + sweep(2, codes=SWEEP_B))
        with self.assertRaisesRegex(ValueError, "mixed sweep modes"):
            compare.compare_separate(a, mixed)

    def test_paired_uses_complete_abba_blocks_and_reports_excluded_passes(self):
        source = self.write_capture("paired", sweep(elapsed=40) +
                                    sweep(2, codes=SWEEP_B, elapsed=20) +
                                    sweep(3, codes=SWEEP_B, elapsed=22) + sweep(4, elapsed=32) +
                                    sweep(5) + sweep(8) + abba(9, elapsed=45))
        paired, = compare.compare_paired(source)["grids"]
        self.assertEqual(paired["reference"]["pass_count"], 4)
        self.assertEqual(paired["candidate"]["pass_count"], 4)
        self.assertEqual(paired["excluded_pass_counts"], {"A": 2, "B": 0})
        self.assertEqual(paired["complete_abba_blocks"], 2)
        self.assertEqual(paired["paired_block_delta_candidate_minus_reference"]["elapsed_ms"],
                         {"median": -7.5, "min": -15, "max": 0})

    def test_paired_requires_correct_schedule_and_matching_complete_blocks(self):
        cases = {
            "wrong-mode": (sweep(codes=SWEEP_B), "mode does not match"),
            "gap": (sweep() + sweep(3, codes=SWEEP_B) + sweep(4), "no complete matching ABBA"),
            "mismatch": (abba(1) + sweep(5, step=2500) + sweep(6, codes=SWEEP_B)
                         + sweep(7, codes=SWEEP_B) + sweep(8), "no complete matching ABBA"),
        }
        for label, (frames, reason) in cases.items():
            with self.subTest(label=label), self.assertRaisesRegex(ValueError, reason):
                compare.compare_paired(self.write_capture(label, frames))

    def test_rejects_bad_groups_resets_and_faults(self):
        grid, timing, rssi = sweep()
        bad_checksum = timing[:-4] + b"00\r\n"
        cases = [
            ("empty", [frame(0x124)], "no completed sweeps"),
            ("orphan", [timing, rssi], "orphan"),
            ("partial", [grid, timing], "incomplete sweep"),
            ("wrong-order", [grid, rssi, timing], "missing, reordered or duplicated"),
            ("repeat-fragment", [grid, timing, timing, rssi], "missing, reordered or duplicated"),
            ("interruption", [grid, timing, frame(0x131), rssi], "missing, reordered or duplicated"),
            ("offset-gap", [grid, b"noise", timing, rssi], "nonconsecutive"),
            ("bad-checksum", [grid, bad_checksum, rssi], "valid checksum"),
            ("repeat-pass", sweep() + sweep(), "duplicate, decreasing or reset"),
            ("seq-reset", sweep(2) + sweep(1), "duplicate, decreasing or reset"),
            ("boot-reset", sweep() + [frame(0x100)], "reset or concatenated"),
            ("double-boot", [frame(0x124), frame(0x124)] + sweep(), "reset or concatenated"),
            ("fault", sweep() + [frame(0xE100000A)], "fault record"),
            ("radio-fault", [frame(0x173, 4, 0xE055)] + sweep(), "fault record"),
        ]
        for name, frames, reason in cases:
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, reason):
                compare.read_sweeps(self.write_capture(name, frames), "test")

    def test_rejects_invalid_wire_values(self):
        cases = [
            {"sequence": 0}, {"bins": 0}, {"bins": 82}, {"start": 0},
            {"step": 0}, {"start": 0xFFFFFFFF}, {"elapsed": 0}, {"elapsed": 65535},
            {"cycles": 0}, {"cycles": 0xFFFFFFFF}, {"cycles": 9_000_000},
            {"reads": 0}, {"writes": 0}, {"reads": 65535}, {"writes": 65535},
            {"high": 512}, {"low": 51}, {"strongest": 3}, {"fresh": 2},
            {"total": 69}, {"total": 111}, {"bins": 1, "fresh": 1, "strongest": 0},
        ]
        for index, changes in enumerate(cases):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                compare.read_sweeps(self.write_capture(str(index), sweep(**changes)), "test")
        one_bin = sweep(bins=1, fresh=1, strongest=0, low=0, high=0, total=0)
        self.assertEqual(compare.read_sweeps(self.write_capture("zero-rssi", one_bin),
                                            "test")[0].min_raw, 0)

    def test_rejects_corrupted_json_and_field_types(self):
        event = parse_frame(sweep()[0])
        for index, changes in enumerate((
            {"checksum_valid": False}, {"checksum_valid": 1}, {"code": "0x17D"},
            {"code": False}, {"details": [-1, 1, 2]}, {"details": [2**32, 1, 2]},
            {"details": [False, 1, 2]}, {"details": [1, 2]},
        )):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                compare.read_sweeps(self.write_events(str(index), [event | changes]), "test")
        malformed = self.root / "malformed.jsonl"
        for content in ('{"code":', '{"code":1,"code":2}', ""):
            malformed.write_text(content, encoding="utf-8")
            with self.subTest(content=content), self.assertRaises(ValueError):
                compare.read_sweeps(malformed, "test")

    def test_cli_returns_json_or_nonzero_and_never_overwrites_output(self):
        a = self.write_capture("a", sweep())
        b = self.write_capture("b", sweep(elapsed=25))
        paired = self.write_capture("paired", abba(1))
        broken = self.write_capture("broken", sweep()[:2])
        output_path = self.root / "report.json"
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            self.assertEqual(compare.main(["--paired", str(paired)]), 0)
            self.assertEqual(compare.main([str(a), str(b), "--output", str(output_path)]), 0)
            self.assertEqual(compare.main([str(a), str(b), "--output", str(output_path)]), 1)
            self.assertEqual(compare.main([str(a), str(broken)]), 1)
        self.assertEqual(json.loads(out.getvalue())["comparison"], "interleaved_abba")
        self.assertEqual(json.loads(output_path.read_text())["comparison"], "separate_captures")
        self.assertIn("incomplete sweep", err.getvalue())


if __name__ == "__main__":
    unittest.main()
