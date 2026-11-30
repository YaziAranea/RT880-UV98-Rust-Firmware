"""UART package source selection, artifact binding and legacy-layout coverage."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import zipfile
from unittest.mock import patch

from export_diagnostic_image import export
import package_uart_probe as packaging
from test_check_elf import diagnostic_fixture


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "repo"
        self.folder = Path(temp.name) / "build"
        self.capture = self.root / "tools/boot-log"
        self.capture.mkdir(parents=True)
        for name in packaging.LEGACY_CAPTURE_HASHES:
            (self.capture / name).write_bytes((packaging.ROOT / "tools/boot-log" / name).read_bytes())
        readme = self.root / "firmware-uart-probe/README-RU.txt"
        readme.parent.mkdir()
        readme.write_text("synthetic package", encoding="utf-8")
        image = self.folder / "image"
        image.mkdir(parents=True)
        elf = image / "UV98-uart-probe-0.1.2.elf"
        elf.write_bytes(diagnostic_fixture())
        self.binary = elf.with_suffix(".bin")
        self.binary.write_bytes(export(elf.read_bytes())[0])
        self.layout = image / "image-layout.json"
        self.metadata = {"elf_sha256": packaging.sha(elf), "bin_sha256": packaging.sha(self.binary)}
        self.layout.write_text(json.dumps(self.metadata), encoding="utf-8")
        report = self.folder / "linked-audit.json"
        report.write_text(json.dumps(dict(self.metadata, passed=True)), encoding="utf-8")
        capture = dict(self.metadata, passed=True, source_report_sha256=packaging.sha(report))
        (self.folder / "capture-integration.json").write_text(json.dumps(capture), encoding="utf-8")
        (self.folder / "verification.json").write_text('{"status":"passed"}', encoding="utf-8")

    def test_repo_capture_only_once_and_no_private_calibration(self):
        private = self.root / "crates/calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
        private.parent.mkdir(parents=True)
        private.write_bytes(b"private")
        result = packaging.package(self.folder, self.root)
        self.assertTrue(Path(result["archive"]).is_file())
        with zipfile.ZipFile(self.folder / "source.zip") as archive:
            self.assertEqual(len(archive.namelist()), result["source_files"])
            self.assertEqual(len(archive.namelist()), len(set(archive.namelist())))
            self.assertNotIn(private.relative_to(self.root).as_posix(), archive.namelist())
            for name in packaging.LEGACY_CAPTURE_HASHES:
                self.assertEqual(archive.read("tools/boot-log/" + name),
                                 (self.folder / "capture" / name).read_bytes())

    def test_reject_changed_bin_even_with_matching_updated_hash(self):
        modified = bytearray(self.binary.read_bytes())
        modified[-1] ^= 1
        self.binary.write_bytes(modified)
        self.metadata["bin_sha256"] = hashlib.sha256(modified).hexdigest()
        self.layout.write_text(json.dumps(self.metadata), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "audited ELF"):
            packaging.package(self.folder, self.root)
        self.assertFalse((self.folder / "source.zip").exists())

    def test_legacy_fallback_requires_known_files_and_absent_repo_directory(self):
        legacy = self.root.parent / "live-hardware"
        self.capture.rename(legacy)
        # The maintained decoder has moved on. It must not qualify as the
        # historical copy merely because it was placed in live-hardware.
        with self.assertRaisesRegex(ValueError, "Legacy capture tool mismatch"):
            packaging.capture_files(self.root)
        fixture = b"# fixture\n"
        pins = dict.fromkeys(packaging.LEGACY_CAPTURE_HASHES, hashlib.sha256(fixture).hexdigest())
        for name in pins:
            (legacy / name).write_bytes(fixture.replace(b'\n', b'\r\n'))
        with patch.object(packaging, "LEGACY_CAPTURE_HASHES", pins):
            self.assertEqual(packaging.capture_files(self.root)["capture_boot_log.py"],
                             (legacy / "capture_boot_log.py").read_bytes())
            (legacy / "capture_boot_log.py").write_text("different", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Legacy capture tool mismatch"):
                packaging.package(self.folder, self.root)
        self.capture.mkdir()
        with self.assertRaises(FileNotFoundError):
            packaging.package(self.folder, self.root)
        self.assertFalse((self.folder / "source.zip").exists())


if __name__ == "__main__":
    unittest.main()
