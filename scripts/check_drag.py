#!/usr/bin/env python3
"""Fail on an HTML drag that starts in the page where the app cannot drop it.

In the desktop app Tauri's drag-drop handler answers every drag over the web
view, so WebKit never sends `dragover` or `drop` to the page: an HTML drag
started in the page moves nothing inside the window (projects in the list,
editor tabs and Later rows did nothing on the owner's Mac, 2026-12-11). A drag
within the page follows the pointer (`ui/src/kit/press-drag.ts`); an HTML drag
is only for files leaving the window, and only where the app cannot do that
natively, so its `draggable` names `filesOut`. `draggable="false"` is fine.
Usage: check_drag.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DRAGGABLE = re.compile(r"""\bdraggable=(?:"([^"]*)"|\{([^}]*)\}|([^\s>]+))""")


def offending(text):
    """The `draggable` values of `text` that make an HTML drag the app never drops."""
    found = []
    for m in DRAGGABLE.finditer(text):
        quoted, expr, bare = m.groups()
        value = quoted if quoted is not None else expr if expr is not None else bare
        if value.strip() == "false" or (expr is not None and "filesOut" in expr):
            continue
        found.append(m.group(0))
    return found


def main():
    bad = []
    for path in sorted((ROOT / "ui/src").rglob("*.svelte")):
        for hit in offending(path.read_text(encoding="utf-8")):
            bad.append(f"{path.relative_to(ROOT)}: {hit}")
    if bad:
        print("An HTML drag started in the page never drops in the desktop app; use kit/press-drag.ts:")
        print("\n".join(f"  {line}" for line in bad))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
