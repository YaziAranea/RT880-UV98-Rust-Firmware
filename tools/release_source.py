"""Optional provenance lock for a packaged release; ordinary source archives need no Git."""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def identity(commit, root=ROOT):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root).decode("utf-8").strip()

    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("expected a full source commit")
    if Path(git("rev-parse", "--show-toplevel")).resolve() != root.resolve():
        raise ValueError("unexpected Git worktree")
    if git("rev-parse", "HEAD") != commit or git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("source checkout is not clean at the selected commit")
    return {"source_commit": commit, "source_tree": git("rev-parse", "HEAD^{tree}")}


if __name__ == "__main__":
    print(identity(sys.argv[1])["source_tree"])
