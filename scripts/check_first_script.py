#!/usr/bin/env python3
"""Fail when the window's first script reaches CodeMirror.

The editor's CodeMirror part (ui/src/editor/engine.ts) is a chunk of its own,
loaded once a project opens (ui/src/editor/load-engine.ts); a static import of
it from code the window loads at start would put it back into the first
script. This follows static imports from ui/src/main.ts (not `import type`,
not `import()`) and names the chain to each CodeMirror import it finds.
Usage: check_first_script.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ENTRY = "ui/src/main.ts"
# Packages that belong in the editor's chunk only.
HEAVY = re.compile(r"^(@codemirror/|@lezer/|codemirror$)")

IMPORT = re.compile(
    r"""^[ \t]*(?:import|export)\s+(?!type\s)(?:[\w*{}\s,$]+?\s+from\s+)?["']([^"']+)["']""",
    re.MULTILINE,
)
SCRIPT = re.compile(r"<script\b[^>]*>(.*?)</script>", re.DOTALL)
COMMENT = re.compile(r"/\*.*?\*/|//[^\n]*", re.DOTALL)
SUFFIXES = ("", ".ts", ".js", ".svelte", "/index.ts")


def imports(text, svelte=False):
    """The specifiers of `text`'s static value imports and re-exports."""
    if svelte:
        text = "\n".join(SCRIPT.findall(text))
    return IMPORT.findall(COMMENT.sub("", text))


def resolve(source, spec, exists):
    """The file a relative `spec` in `source` names, or None for a package."""
    if not spec.startswith("."):
        return None
    base = (pathlib.PurePosixPath(source).parent / spec).as_posix()
    parts = []
    for part in base.split("/"):
        if part == "..":
            parts.pop()
        elif part != ".":
            parts.append(part)
    base = "/".join(parts)
    for suffix in SUFFIXES:
        if exists(base + suffix):
            return base + suffix
    return None


def heavy_chains(entry, read, exists):
    """For each CodeMirror import reached from `entry`: the chain of files to it."""
    came_from = {entry: None}
    queue = [entry]
    found = []
    while queue:
        path = queue.pop(0)
        for spec in imports(read(path), path.endswith(".svelte")):
            if HEAVY.match(spec):
                chain = [spec]
                at = path
                while at:
                    chain.append(at)
                    at = came_from[at]
                found.append(" > ".join(reversed(chain)))
                continue
            target = resolve(path, spec, exists)
            if target and target not in came_from and not target.endswith((".css", ".json", ".wasm")):
                came_from[target] = path
                queue.append(target)
    return found


def main():
    found = heavy_chains(
        ENTRY,
        lambda path: (ROOT / path).read_text(encoding="utf-8"),
        lambda path: (ROOT / path).is_file(),
    )
    for chain in found:
        print(f"error: the first script reaches CodeMirror (go through editor/load-engine.ts): {chain}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
