"""Synthetic frames only. Tests neither open serial devices nor use hardware."""
from __future__ import annotations

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import rt880_diagnostics as tool
from uart_decoder import MAX_CAPTURE_BYTES, SWEEP_A, SWEEP_B


def frame(code, a=0, b=0, c=0):
    body = f"UV98D1 {code:08X} {a:08X} {b:08X} {c:08X}".encode("ascii")
    return body + f"*{sum(body) & 255:02X}\r\n".encode("ascii")


def rx(counters=range(1, 9), seen=1):
    raw = bytes(counters)
    return frame(0x19C, int.from_bytes(raw[:4], "little"),
                 int.from_bytes(raw[4:], "little"), seen)


def abba(first=1, last=12, read_count=11, levels=None):
    data = frame(0x300) + frame(0x100) + frame(0x124)
    bins = 11
    for seq in range(first, last + 1):
        is_b = (seq - 1) % 4 in (1, 2)
        codes = SWEEP_B if is_b else SWEEP_A
        level = (81 if is_b else 80) if levels is None else levels[(seq - 1) // 4][is_b]
        data += frame(codes[0], 14500000, 1250, bins << 24 | seq)
        data += frame(codes[1], 139 if is_b else 220, 11_000_000, (read_count * bins) << 16 | (7*bins))
        data += frame(codes[2], level * bins, 40 << 16 | 200, 3 << 16 | bins)
        data += frame(0x131)
    return data


class DiagnosticsTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.capture = Path(temp.name) / "пример с пробелом.bin"

    def invoke(self, mode, raw, *, as_json=True):
        self.capture.write_bytes(raw)
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            with patch.dict(sys.modules, {"serial": None, "pyserial": None}):
                code = tool.main([mode, str(self.capture), *(("--json",) if as_json else ())])
        self.assertEqual(self.capture.read_bytes(), raw)  # no mutation
        return code, json.loads(out.getvalue()) if as_json else out.getvalue(), err.getvalue()

    def test_every_counter_is_little_endian_and_in_the_right_lane(self):
        result, body, err = self.invoke("rx", rx())
        self.assertEqual((result, err), (0, ""))
        self.assertEqual(body["status"], "report_found")
        self.assertEqual(body["last_report"]["counters"], dict(zip(
            ("dtmf_accepted", "dtmf_rejected_no_carrier_at_final_status",
             "dtmf_rejected_with_carrier", "radio_name_crc_snapshot_rejected",
             "radio_name_rejected_pending_irq", "radio_name_accepted",
             "radio_name_rejected_after_crc", "dtmf_irq_decoder_valid"), range(1, 9))))
        self.assertIs(body["last_report"]["carrier_observed_before_quiet_flush"], True)

    def test_flag_clear_can_coexist_with_a_nonzero_report(self):
        result, body, _ = self.invoke("rx", rx(seen=0))
        self.assertEqual(result, 0)
        self.assertIs(body["last_report"]["carrier_observed_before_quiet_flush"], False)

    def test_bare_carrier_is_not_success_or_loss(self):
        result, body, _ = self.invoke("rx", rx([0]*8), as_json=False)
        self.assertEqual(result, 0)
        self.assertIn("Отмечена только несущая", body)
        self.assertIn("нельзя установить точную причину", body)

    def test_saturated_counter_is_lower_bound(self):
        values = bytes((255, 0, 0, 0, 0, 255, 0, 5))
        _, body, _ = self.invoke("rx", rx(values))
        self.assertEqual(body["last_report"]["saturated_counters"],
                         ["dtmf_accepted", "radio_name_accepted"])
        _, text, _ = self.invoke("rx", rx(values), as_json=False)
        self.assertEqual(text.count("≥255"), 2)

    def test_new_boot_does_not_reuse_previous_reception(self):
        result, body, _ = self.invoke("rx", frame(0x300) + rx() + frame(0x100))
        self.assertEqual((result, body["status"], body["last_report"]), (2, "no_report", None))
        result, body, _ = self.invoke("rx", frame(0x300) + rx() + frame(0x100) + rx([2]*8))
        self.assertEqual(result, 0)
        self.assertEqual(body["last_report"]["counters"]["dtmf_accepted"], 2)

    def test_resetless_stream_selects_last_report_never_sum(self):
        result, body, _ = self.invoke("rx", rx([250]*8) + rx([5]*8))
        self.assertEqual(result, 0)
        self.assertEqual(body["last_report"]["counters"]["dtmf_accepted"], 5)
        self.assertEqual(body["last_report"]["saturated_counters"], [])

    def test_new_payload_unknown_does_not_fall_back(self):
        for bad in (rx(seen=2), rx([0]*8, seen=0)):
            with self.subTest(payload=bad):
                result, body, _ = self.invoke("rx", rx() + bad)
                self.assertEqual((result, body["status"], body["last_report"]),
                                 (2, "invalid_report", None))
                self.assertEqual(body["unsupported_0x19c_payloads"], 1)

    def test_corrupt_and_truncated_frames_are_not_evidence(self):
        future = rx([5]*8)
        damaged = b"U" + future[1:-4] + bytes((48 if future[-4] != 48 else 49,)) + future[-3:]
        result, body, _ = self.invoke("rx", rx() + damaged + future[:-4])
        self.assertEqual(result, 0)
        self.assertEqual(body["rejected_uart_frames"], 2)
        self.assertEqual(body["rejected_frames_after_last_boot_or_report"], 2)
        self.assertEqual(body["last_report"]["counters"]["dtmf_accepted"], 1)

    def test_no_report_is_not_zero_counts(self):
        for raw in (b"", frame(0x300), b"UART noise"):
            result, body, _ = self.invoke("rx", raw)
            self.assertEqual((result, body["status"], body["last_report"]), (2, "no_report", None))

    def test_input_size_bound_enforced(self):
        result, body, _ = self.invoke("rx", b"x" * (MAX_CAPTURE_BYTES + 1))
        self.assertEqual(result, 1)
        self.assertIn("128 КиБ", body["error"])
        result, body, _ = self.invoke("rx", b"x" * (MAX_CAPTURE_BYTES - len(rx())) + rx())
        self.assertEqual(result, 0)
        self.assertEqual(body["valid_uart_frames"], 1)

    @unittest.skipUnless(hasattr(os, "mkfifo"), "POSIX-only pipe fixture")
    def test_fifo_never_opened(self):
        os.mkfifo(self.capture)
        with patch.object(Path, "open", side_effect=AssertionError("pipe opened")):
            with self.assertRaisesRegex(ValueError, "обычный локальный файл"):
                tool.load_uart(self.capture)

    def test_json_never_echoes_unrelated_frequency_or_fault_text_or_path(self):
        hidden = frame(0x170, 1, 14512345, 0) + frame(0xE010, 4, 0, 0)
        hidden += frame(0x1F000000, int.from_bytes(b"SECR", "little"))
        result, body, _ = self.invoke("rx", hidden + rx())
        self.assertEqual(result, 0)
        public = json.dumps(body, ensure_ascii=False)
        for forbidden in ("14512345", "SECR", "пример с пробелом", "details_hex"):
            self.assertNotIn(forbidden, public)

    def test_good_abba_proves_sequence_and_operations_but_not_sensitivity(self):
        result, body, _ = self.invoke("abba", abba())
        self.assertEqual((result, body["status"]), (0, "verified"))
        self.assertEqual(body["metrics"]["operations_per_bin"], {"reads": 11, "writes": 7})
        self.assertEqual(body["metrics"]["rssi_mean_paired_block_delta_raw"], 1)
        self.assertNotIn("14500000", json.dumps(body))

    def test_missing_start_and_equal_wrong_bus_counts_fail(self):
        for raw, refusal in ((abba(5, 16), "1–12"), (abba(9, 20), "1–12"),
                              (abba(read_count=12), "expected 11"),
                              (abba() + frame(0x300), "reset"),
                              (abba() + rx()[:12], "decoder rejected")):
            with self.subTest(refusal=refusal):
                result, body, _ = self.invoke("abba", raw)
                self.assertEqual((result, body["status"]), (1, "failed"))
                self.assertIn(refusal, body["error"])

    def test_opposite_rssi_signs_never_reduce_to_single_headline(self):
        raw = abba(levels=[(160, 161), (168, 169), (176, 162)])
        result, body, _ = self.invoke("abba", raw)
        self.assertEqual(result, 0)
        metric = body["metrics"]
        self.assertEqual((metric["rssi_mean_delta_raw"],
                          metric["rssi_mean_paired_block_delta_raw"]), (-6, 1))
        self.assertIn("opposite signs", body["warnings"][0])
        _, text, _ = self.invoke("abba", raw, as_json=False)
        self.assertIn("Направление изменения не подтверждено", text)

    def test_shipped_example_has_exactly_four_complete_frames(self):
        events, source = tool.load_uart(Path(tool.__file__).with_name("example-uart.log"))
        body = tool.last_rx(events, source)
        self.assertEqual((source.valid_frames, source.rejected_frames), (4, 0))
        self.assertEqual(body["last_report"]["counters"]["dtmf_accepted"], 6)

    def test_cli_actual_entrypoint_has_no_serial_operation(self):
        self.capture.write_bytes(rx())
        runner = [sys.executable, "-B", str(Path(tool.__file__))]
        ok = subprocess.run([*runner, "rx", str(self.capture), "--json"], capture_output=True, check=True)
        self.assertEqual(json.loads(ok.stdout)["status"], "report_found")
        fail = subprocess.run([*runner, "--listen"], capture_output=True)
        self.assertEqual(fail.returncode, 2)


if __name__ == "__main__":
    unittest.main()
