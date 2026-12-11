#!/usr/bin/env python3
"""Fail on a UI test file that calls `vi.mock` outside the isolated project.

The shared Vitest project runs every file in one worker with one set of
modules (ui/vite.config.ts, `isolate: false`). `vi.mock` there replaces a
module only if no file before it in the run loaded the real one: a test
passes alone and in one order, and fails when the gate runs a different
set of files (QuickLook.test.ts drew a PDF with the real PDF.js, 2026-12-11).
A file that mocks a module must be in ISOLATED, which gives it modules of
its own. This reads every `*.test.ts` under ui/src, leaves out `//`
comments, and names each file that calls `vi.mock(` but is not listed.
Usage: check_vi_mock.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CONFIG = ROOT / "ui" / "vite.config.ts"
MOCK = re.compile(r"\bvi\.(?:mock|doMock)\(")


def isolated(config):
    """The paths in `config`'s ISOLATED list, relative to ui/."""
    block = re.search(r"const ISOLATED = \[(.*?)\];", config, re.S)
    if not block:
        return set()
    lines = [line.split("//", 1)[0] for line in block.group(1).splitlines()]
    return set(re.findall(r'"([^"]+)"', "\n".join(lines)))


def mocks(text):
    """Whether `text` calls vi.mock or vi.doMock outside `//` comments."""
    return any(MOCK.search(line.split("//", 1)[0]) for line in text.splitlines())


def main():
    listed = isolated(CONFIG.read_text(encoding="utf-8"))
    found = []
    for path in sorted((ROOT / "ui" / "src").rglob("*.test.ts")):
        name = path.relative_to(ROOT / "ui").as_posix()
        if name not in listed and mocks(path.read_text(encoding="utf-8")):
            found.append(name)
    if found:
        print("These test files call vi.mock; add them to ISOLATED in ui/vite.config.ts:")
        for name in found:
            print(f"  {name}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
