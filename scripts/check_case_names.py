#!/usr/bin/env python3
"""Fail when two tracked paths differ only in letter case.

macOS and Windows file systems ignore case by default, so such paths share
one file there: every checkout shows it as modified and one version is lost.
Usage: check_case_names.py   (reads `git ls-files` in the repository root)
"""

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def clashes(paths):
    """Groups of paths, or of their folders, that are equal ignoring case."""
    seen = {}
    for path in paths:
        parts = path.split("/")
        # A folder clashes too (src/A/x and src/a/y), so check every prefix.
        for end in range(1, len(parts) + 1):
            name = "/".join(parts[:end])
            seen.setdefault(name.casefold(), set()).add(name)
    return sorted(sorted(names) for names in seen.values() if len(names) > 1)


def main():
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True)
    found = clashes(p for p in out.stdout.decode().split("\0") if p)
    for names in found:
        print(f"error: paths differ only in case (one file on macOS and Windows): {', '.join(names)}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
