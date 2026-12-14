"""Offline regressions for R65 staging; no private or release inputs."""
from hashlib import shake_256
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import package_r65 as kit


class TestPackage(unittest.TestCase):
    def test_wire_digest_covers_the_entire_template(self):
        original = shake_256(b"uv98-mock").digest(251904)
        expected = "753da14a688cebd8b191985f4c219be1e7231c48328064919b6be64eac4c3f1f"
        self.assertEqual(kit.wire_digest(original), expected)
        for pos in (0, 1023, 1024, 65536, 131072, 196608, len(original) - 1):
            with self.subTest(pos=pos):
                changed = bytearray(original)
                changed[pos] ^= 1
                self.assertNotEqual(kit.wire_digest(changed), expected)
        for wrong in (original[:-1], original + b"\0"):
            with self.assertRaises(ValueError):
                kit.wire_digest(wrong)

    def test_zip_is_order_independent_and_round_trips(self):
        files = {"b.txt": b"B", "docs/a.txt": b"A"}
        first = kit.archive(files)
        self.assertEqual(first, kit.archive(dict(reversed(files.items()))))
        self.assertEqual(kit.checksums(files).decode().splitlines()[0],
                         f"{kit.sha(b'B')}  b.txt")
        with ZipFile(BytesIO(first)) as z:
            self.assertEqual({n: z.read(n) for n in z.namelist()}, files)
        for name in ("B.txt", "/file", "a//b", "x/../b", r"dir\f", "x\ny", "C:file"):
            with self.assertRaises(ValueError):
                kit.archive({**files, name: b"unexpected"})

    def test_existing_output_is_never_mixed_with_new_files(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            old = root / "old"
            old.write_bytes(b"old")
            with self.assertRaises(FileExistsError):
                kit.build("0" * 40, root, root, old, root)
            self.assertEqual(list(root.iterdir()), [old])
            self.assertEqual(old.read_bytes(), b"old")
            with self.assertRaisesRegex(ValueError, "license archive"):
                kit.license_files(old)

    def test_incomplete_or_different_source_receipts_refuse_before_staging(self):
        with TemporaryDirectory() as tmp, patch.object(kit, "ROOT", Path(tmp)):
            root = Path(tmp)
            (root / "validation").mkdir()
            expected = {"source_commit": "a" * 40, "source_tree": "b" * 40}
            for wrong in ({}, {**expected, "source_commit": "c" * 40},
                          {**expected, "source_tree": "d" * 40}):
                (root / "flash-budget.json").write_bytes(kit.encoded(wrong))
                (root / "validation/cps-build-summary.json").write_bytes(kit.encoded(wrong))
                with self.assertRaisesRegex(ValueError, "ARM receipt"):
                    kit.checked_images(root, expected, {})
                with self.assertRaisesRegex(ValueError, "public reproducible"):
                    kit.checked_cps(root, expected, {})

    def test_binary_path_gate_handles_native_and_utf16(self):
        kit.clean_binary(b"/rust/lib/x.rs")
        for path in (r"C:\Users\Example\AppData", "/home/example/work", "/workspace/stage"):
            for encoding in ("utf-8", "utf-16-le"):
                with self.assertRaisesRegex(ValueError, "local build path"):
                    kit.clean_binary(path.encode(encoding))

    def test_pins_are_independent_and_ordered(self):
        pins = kit.pinned()
        self.assertEqual(tuple(pins), ("ru", "en", "de"))
        self.assertEqual(len(set(pins.values())), 3)
