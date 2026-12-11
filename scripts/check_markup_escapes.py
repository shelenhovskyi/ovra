#!/usr/bin/env python3
"""Fail on a JavaScript escape (`\\n`, `\\t`, `\\r`, `\\u…`) in Svelte markup text.

In a Svelte template a quoted attribute value or a text node is HTML, not a
JavaScript string: `title="a\\nb"` shows the two characters `\\` and `n`, and
a tooltip read "⌘1\\n~/Projects/…" (2026-12-11). A line break there belongs in
an expression (`title={`a\\nb`}` or `{"\\n"}`). This reads every `.svelte`
file under ui/src, leaves out `<script>`, `<style>`, HTML comments and
everything inside `{…}`, and names each escape left in the plain text.
Usage: check_markup_escapes.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
BLOCKS = re.compile(r"<(script|style)\b[^>]*>.*?</\1>|<!--.*?-->", re.DOTALL)
ESCAPE = re.compile(r"\\(?:[ntr]|u[0-9a-fA-F{])")


def plain(text):
    """`text` with code, comments and `{…}` blanked out, line breaks kept so line numbers hold."""
    text = BLOCKS.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)
    out = []
    depth = 0
    for c in text:
        if c == "{":
            depth += 1
        if depth > 0:
            out.append("\n" if c == "\n" else " ")
        else:
            out.append(c)
        if c == "}" and depth > 0:
            depth -= 1
    return "".join(out)


def escapes(text):
    """The 1-based line of each escape in `text`'s markup."""
    shown = plain(text)
    return [shown.count("\n", 0, m.start()) + 1 for m in ESCAPE.finditer(shown)]


def main():
    found = []
    for path in sorted((ROOT / "ui/src").rglob("*.svelte")):
        for line in escapes(path.read_text(encoding="utf-8")):
            found.append(f"{path.relative_to(ROOT)}:{line}")
    if found:
        print("A JavaScript escape in Svelte markup is shown as typed; put it in an expression ({`...\\n...`}):")
        for where in found:
            print(f"  {where}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
