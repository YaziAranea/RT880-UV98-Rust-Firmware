"""A locale that exceeds the reserve must never leave a usable release folder."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import build_release


class ReleaseMatrixTests(unittest.TestCase):
    def run_matrix(self, destination, failing=None):
        def build(language, target_dir, stage, profile):
            folder = stage / language
            folder.mkdir()
            (folder / "test.bin").write_bytes(language.encode())
            return {"language": language, "status": "below_minimum" if language == failing else "passed"}

        with patch.object(build_release, "tool"), patch.object(build_release, "build_locale", side_effect=build) as calls:
            if failing:
                with self.assertRaisesRegex(ValueError, failing.upper()):
                    build_release.build_release(destination)
            else:
                build_release.build_release(destination)
            self.assertEqual([call.args[0] for call in calls.call_args_list], list(build_release.LANGUAGES))

    def test_any_low_language_hides_all_three_and_retry_succeeds(self):
        with TemporaryDirectory() as directory:
            destination = Path(directory) / "images"
            for failing in build_release.LANGUAGES:
                self.run_matrix(destination, failing)
                self.assertFalse(destination.exists())
            self.run_matrix(destination)
            summary = json.loads((destination / "flash-budget.json").read_text())
            self.assertEqual(set(summary["languages"]), set(build_release.LANGUAGES))
            with self.assertRaises(FileExistsError):
                build_release.build_release(destination)


class HostLinkerTests(unittest.TestCase):
    ARGS = ["cargo", "build", "--target", build_release.TARGET, "--locked"]

    def test_gnullvm_fallback_only_changes_host_linker_in_child(self):
        import subprocess

        failure = subprocess.CompletedProcess(
            self.ARGS, 101, stderr=b"error: linker `x86_64-w64-mingw32-clang` not found\n"
        )
        with TemporaryDirectory() as folder:
            linker = Path(folder) / "lib/rustlib" / build_release.HOST / "bin/rust-lld.exe"
            linker.parent.mkdir(parents=True)
            linker.touch()
            with patch.object(build_release.sys, "platform", "win32"), \
                    patch.dict(build_release.os.environ, {"RUSTC": "my-rustc"}, clear=True), \
                    patch.object(subprocess, "check_output",
                                 side_effect=["host: " + build_release.HOST, folder]) as probe, \
                    patch.object(subprocess, "run", side_effect=[failure, None]) as call:
                build_release.cargo_build(self.ARGS)
                self.assertEqual(len(call.call_args_list), 2)
                self.assertEqual(probe.call_args_list[0].args[0], ["my-rustc", "-vV"])
                self.assertEqual(call.call_args.args[0], self.ARGS)
                self.assertTrue(call.call_args.kwargs["check"])
                self.assertEqual(call.call_args.kwargs["env"], {
                    "RUSTC": "my-rustc", build_release.HOST_LINKER: str(linker)})
                self.assertNotIn(build_release.HOST_LINKER, build_release.os.environ)

    def test_existing_linker_and_other_hosts_are_untouched(self):
        import subprocess

        for platform, settings in (("linux", {}), ("win32", {build_release.HOST_LINKER: "custom"})):
            with patch.object(build_release.sys, "platform", platform), \
                    patch.dict(build_release.os.environ, settings, clear=True), \
                    patch.object(subprocess, "run") as call:
                build_release.cargo_build(self.ARGS)
                call.assert_called_once_with(self.ARGS, cwd=build_release.ROOT, check=True)

    def test_real_build_errors_and_missing_configured_linkers_are_not_retried(self):
        import subprocess

        for message in (b"error: compiler failed", b"error: linker `custom.exe` not found"):
            failure = subprocess.CompletedProcess(self.ARGS, 101, stderr=message)
            with patch.object(build_release.sys, "platform", "win32"), \
                    patch.dict(build_release.os.environ, {}, clear=True), \
                    patch.object(build_release.sys, "stderr"), \
                    patch.object(subprocess, "run", return_value=failure) as call:
                with self.assertRaises(subprocess.CalledProcessError):
                    build_release.cargo_build(self.ARGS)
                call.assert_called_once()
