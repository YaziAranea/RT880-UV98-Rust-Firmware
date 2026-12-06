import tempfile
import unittest
import zlib
from pathlib import Path

from rollback_tone_keys import convert, save


def record(keys, digest=1, voice=10):
    data = bytearray(152)
    data[:12] = b"UV98OPSETv1\0"
    data[12:44] = bytes([digest]) * 32
    data[60:64] = (voice << 6 | 31).to_bytes(4, "little")
    data[93:103] = bytes(keys)
    return bytes(data) + zlib.crc32(data).to_bytes(4, "little")


class RollbackKeys(unittest.TestCase):
    def test_all_digits_preserve_current_non_tone_settings(self):
        old = record(range(10))
        for index in range(10):
            for action in (18, 19):
                keys = [16] * 10
                keys[index] = action
                current = record(keys, voice=7)
                keys[index] = index
                self.assertEqual(convert(old, current), record(keys, voice=7))
        self.assertEqual(convert(old, record([18, 19] * 5)), old)
        self.assertEqual(convert(old, record([9] * 10)), record([9] * 10))

    def test_rejects_mismatched_truncated_corrupt_or_invalid_inputs(self):
        old = record(range(10))
        for bad in [old[:-1], old + b"!", old[:-1] + bytes([old[-1] ^ 1]),
                    record(range(10), 2), record(range(10), 0), record(range(10), voice=12),
                    record([17] * 10), record([20] * 10)]:
            with self.assertRaises(ValueError):
                convert(old, bad)
        with self.assertRaises(ValueError):
            convert(record([18] * 10), old)

    def test_cannot_overwrite_either_input_or_existing_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            old, new, out = [Path(tmp) / f for f in ("old", "new", "out")]
            old.write_bytes(record(range(10)))
            new.write_bytes(record([19] * 10))
            save(old, new, out)
            self.assertEqual(out.read_bytes(), old.read_bytes())
            for path in (old, new, out):
                with self.assertRaises(FileExistsError):
                    save(old, new, path)
            self.assertEqual(new.read_bytes(), record([19] * 10))
