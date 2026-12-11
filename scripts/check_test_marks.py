#!/usr/bin/env python3
"""Fail on a test that is switched off or focused instead of fixed.

A flaky or failing test is a bug to fix, never to skip (CLAUDE.md, "Test
speed"). This names:
- `.only(` and `.fixme(` on a Vitest or Playwright test, suite or step:
  `only` silently drops every other test, `fixme` is a skip by another name;
- `.skip(` that switches a test off for good (`it.skip("name", ...)`,
  `test.skip()`); a skip on a condition with its reason
  (`test.skip(noSandbox, "needs bwrap ...")`) stays allowed;
- `#[ignore]` on a Rust test unless its reason says where it does run: a
  `just` recipe, a CI job, a hand run with `--ignored`, or the test that
  starts it as a helper process
  (`#[ignore = "real Chromium: just browser-live"]`).
Lines that start inside a string (test fixtures of these words) are left out.
Usage: check_test_marks.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIRS = ("crates", "tests", "app", "fuzz", "ui/src", "site/src")
SKIP_DIRS = ("/target/", "/node_modules/", "/dist/")

FOCUS = re.compile(r"^\s*(?:it|test|describe|bench|suite)(?:\.\w+)*\.(only|fixme)\s*\(")
SKIP_FOR_GOOD = re.compile(r"""^\s*(?:it|test|describe|bench|suite)(?:\.\w+)*\.skip\s*\(\s*(?:["'`]|\))""")
IGNORE = re.compile(r'^\s*#\[ignore(?:\s*=\s*"((?:[^"\\]|\\.)*)")?\s*\]')
RUNS_ELSEWHERE = re.compile(r"\bjust [a-z]|\bCI\b|--ignored|\bhelper process\b")


def marks(text, rust):
    """(line, why) for each switched-off or focused test in `text`."""
    found = []
    for number, line in enumerate(text.splitlines(), 1):
        if rust:
            match = IGNORE.match(line)
            if match and not RUNS_ELSEWHERE.search(match.group(1) or ""):
                found.append((number, "#[ignore] without saying where it runs (just recipe, CI job, --ignored, helper process)"))
            continue
        match = FOCUS.match(line)
        if match:
            found.append((number, f".{match.group(1)}( switches the other tests off"))
        elif SKIP_FOR_GOOD.match(line):
            found.append((number, ".skip( without a condition: fix the test instead"))
    return found


def main():
    found = []
    for top in DIRS:
        for path in sorted((ROOT / top).rglob("*")):
            if path.suffix not in (".rs", ".ts", ".js", ".svelte") or not path.is_file():
                continue
            name = path.relative_to(ROOT).as_posix()
            if any(part in f"/{name}" for part in SKIP_DIRS):
                continue
            for line, why in marks(path.read_text(encoding="utf-8"), path.suffix == ".rs"):
                found.append(f"  {name}:{line}: {why}")
    if found:
        print("Tests switched off or focused (fix the test, never skip it):")
        print("\n".join(found))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
