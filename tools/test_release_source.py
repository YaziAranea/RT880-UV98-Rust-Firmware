from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess
import unittest

from release_source import identity


class TestReleaseIdentity(unittest.TestCase):
    def test_accept_exact_clean_checkout_only(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root).decode().strip()

            git("init", "-q")
            p = root / "file"
            p.write_bytes(b"clean")
            git("add", "file")
            git("-c", "user.name=QA", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgsign=false", "commit", "-qm", "clean")
            sha = git("rev-parse", "HEAD")
            self.assertEqual(identity(sha, root),
                             {"source_commit": sha, "source_tree": git("rev-parse", "HEAD^{tree}")})
            for bad in (sha[:8], "0" * 40):
                with self.assertRaises(ValueError):
                    identity(bad, root)
            (root / "subdir").mkdir()
            with self.assertRaises(ValueError):
                identity(sha, root / "subdir")
            extra = root / "unexpected"
            git("config", "status.showUntrackedFiles", "no")
            extra.write_bytes(b"extra")
            with self.assertRaises(ValueError):
                identity(sha, root)
            extra.unlink()
            p.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                identity(sha, root)
            git("add", "file")
            with self.assertRaises(ValueError):
                identity(sha, root)
