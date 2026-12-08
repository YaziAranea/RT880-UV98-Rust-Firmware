"""End-to-end raw UART fixtures. Neither command path opens a COM port in tests."""
from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from capture_boot_log import SWEEP_A, SWEEP_B
import run_sweep_check as check
from test_capture_boot_log import frame
from test_compare_sweeps import FREQUENCY, sweep

BINS = 81


def diagnostic_sweep(sequence, *, start=FREQUENCY, reads_per_bin=None, writes_per_bin=7):
    is_b = (sequence - 1) % 4 in (1, 2)
    return sweep(sequence, codes=SWEEP_B if is_b else SWEEP_A, start=start,
                 elapsed=800 if is_b else 1100, cycles=9_000_000 if is_b else 15_000_000,
                 reads=(11 if reads_per_bin is None else reads_per_bin) * BINS,
                 writes=writes_per_bin * BINS, bins=BINS, fresh=BINS,
                 low=40, high=120, strongest=21, total=(81 if is_b else 80) * BINS)


def diagnostic_capture(values=range(1, 13), **changes):
    frames = [frame(0x300), frame(0x100), frame(0x124)]
    for sequence in values:
        frames.extend(diagnostic_sweep(sequence, **changes))
        frames.append(frame(0x131))
    return frames


class SweepCheckTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.source = self.root / "input.bin"
        self.output = self.root / "output"

    def write_source(self, frames):
        data = b"".join(frames)
        self.source.write_bytes(data)
        return data

    def read_report(self):
        return json.loads((self.output / check.REPORT_NAME).read_text(encoding="utf-8"))

    def invoke(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            rc = check.main(["--output", str(self.output), *args])
        return rc, out.getvalue(), err.getvalue()

    def test_success_from_12_raw_triplets_checks_and_reports_metrics(self):
        raw = self.write_source(diagnostic_capture())
        with patch.object(check.uart, "capture", side_effect=AssertionError("offline COM access")):
            rc, out, err = self.invoke("--decode", str(self.source))
        self.assertEqual(rc, 0)
        self.assertIn("3 ABBA blocks, sweep IDs 1-12", out)
        self.assertIn("-27.27%", out)
        self.assertIn("-40.00%", out)
        self.assertIn("Mean RSSI +1.00 raw", out)
        self.assertEqual(err, "")
        self.assertEqual((self.output / "rx.bin").read_bytes(), raw)
        report = self.read_report()
        self.assertEqual(report["status"], "verified")
        self.assertEqual(report["mode"], "offline_decode")
        self.assertEqual(report["complete_abba_blocks"], 3)
        self.assertEqual(report["sequence"], {"first": 1, "last": 12, "count": 12,
                                              "missing": [], "unexpected": []})
        self.assertEqual(report["warnings"], [])
        self.assertEqual(report["metrics"]["operations_per_bin"], {"reads": 11, "writes": 7})
        self.assertEqual(report["metrics"]["elapsed_ms"]["A"], 1100)
        self.assertEqual(report["metrics"]["elapsed_ms"]["B"], 800)
        self.assertEqual(report["metrics"]["bus_us"]["delta_percent"], -40)
        self.assertEqual(report["metrics"]["rssi_mean_delta_raw"], 1)
        self.assertNotIn(str(FREQUENCY), json.dumps(report))

    def test_warns_when_operation_counts_change_equally(self):
        self.write_source(diagnostic_capture(reads_per_bin=12))
        rc, _, err = self.invoke("--decode", str(self.source))
        self.assertEqual(rc, 0)
        self.assertIn("Both arms measured 12 reads per bin", err)
        self.assertEqual(self.read_report()["metrics"]["operations_per_bin"]["reads"], 12)

    def test_rejects_missing_extra_or_excluded_passes_and_multiple_grids(self):
        cases = {
            "two blocks": diagnostic_capture(range(1, 9)),
            "four blocks": diagnostic_capture(range(1, 17)),
            "excluded pass": diagnostic_capture() + diagnostic_sweep(13),
            "two grids": diagnostic_capture(range(1, 9)) +
            diagnostic_capture(range(9, 13), start=FREQUENCY + 100)[3:],
            "corrupt frame": diagnostic_capture() + [b"UV98D1 BAD\r\n"],
        }
        for index, (name, frames) in enumerate(cases.items()):
            with self.subTest(name=name):
                self.output = self.root / f"output-{index}"
                self.write_source(frames)
                self.assertEqual(self.invoke("--decode", str(self.source))[0], 1)
                self.assertEqual(self.read_report()["status"], "failed")

    def test_rejects_three_complete_blocks_with_gaps(self):
        self.write_source(diagnostic_capture([*range(1, 5), *range(9, 13), *range(17, 21)]))
        rc, _, err = self.invoke("--decode", str(self.source))
        self.assertEqual(rc, 1)
        self.assertEqual(self.read_report()["status"], "failed")
        self.assertIn("consecutive", err)

    def test_rejects_shifted_twelve_sweep_captures_and_reports_why(self):
        for first in (2, 5):
            with self.subTest(first=first):
                last = first + 11
                self.output = self.root / f"shifted-{first}"
                self.write_source(diagnostic_capture(range(first, last + 1)))
                with patch.object(check.uart, "capture", side_effect=AssertionError("offline COM access")):
                    rc, _, err = self.invoke("--decode", str(self.source))
                self.assertEqual(rc, 1)
                self.assertIn(f"expected consecutive sweep IDs 1-12 (observed first {first}, last {last}", err)
                report = self.read_report()
                self.assertEqual(report["status"], "failed")
                self.assertEqual(report["reason"], "unexpected_sweep_sequence")
                self.assertEqual(report["sequence"], {
                    "first": first, "last": last, "count": 12,
                    "missing": list(range(1, first)), "unexpected": list(range(13, last + 1)),
                })

    def test_deferred_skip_frame_explains_failure_without_counting_as_a_pass(self):
        self.write_source(diagnostic_capture(range(2, 14)) + [frame(0x1A3, 1, 1 << 5, 0)])
        rc, _, _ = self.invoke("--decode", str(self.source))
        self.assertEqual(rc, 1)
        self.assertEqual(self.read_report()["sequence"]["missing"], [1])
        output = (self.output / "records.jsonl").read_text(encoding="utf-8")
        records = [json.loads(line) for line in output.splitlines()]
        self.assertEqual(records[-1]["decoded_details"]["reasons"], ["cached_radio_input_busy"])

    def test_rejects_operation_mismatch(self):
        frames = diagnostic_capture()
        first_b = 3 + 4
        frames[first_b:first_b + 3] = diagnostic_sweep(2, writes_per_bin=8)
        self.write_source(frames)
        rc, _, err = self.invoke("--decode", str(self.source))
        self.assertEqual(rc, 1)
        self.assertIn("writes differ between arms", err)
        self.assertEqual(self.read_report()["status"], "failed")

    def test_requires_new_output_directory(self):
        self.write_source(diagnostic_capture())
        self.output.mkdir()
        sentinel = self.output / "sentinel"
        sentinel.write_bytes(b"keep")
        self.assertEqual(self.invoke("--decode", str(self.source))[0], 1)
        self.assertEqual(list(self.output.iterdir()), [sentinel])
        self.assertEqual(sentinel.read_bytes(), b"keep")

    def test_requires_explicit_valid_port_for_live_capture(self):
        with patch.object(check.uart, "capture") as capture:
            for args in ((), ("--listen",), ("--listen", "--port", "COM22"),
                         ("--decode", str(self.source), "--port", "COM20")):
                with self.subTest(args=args), self.assertRaises(SystemExit) as aborted:
                    self.invoke(*args)
                self.assertEqual(aborted.exception.code, 2)
            capture.assert_not_called()

    def test_explicit_live_path_reuses_capture_and_filters_raw_console_frames(self):
        self.write_source(diagnostic_capture())

        def fake_capture(port, output, duration, *, announce):
            self.assertEqual((port, duration), ("COM21", 42))
            announce("LISTENING COM21")
            announce(f"BOOTLOG spectrum_sweep_grid 0x0000017D {FREQUENCY}")
            report = check.uart.decode_file(self.source, output)
            return report | {"status": "capture_complete"}

        with patch.object(check.uart, "capture", side_effect=fake_capture) as capture:
            rc, out, err = self.invoke("--listen", "--port", "COM21", "--duration", "42")
        capture.assert_called_once()
        self.assertEqual(rc, 0)
        self.assertIn("RX only", out)
        self.assertNotIn(str(FREQUENCY), out)
        self.assertEqual(err, "")
        self.assertEqual(self.read_report()["mode"], "passive_listen")


if __name__ == "__main__":
    unittest.main()
