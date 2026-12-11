#!/usr/bin/env python3
"""Nothing moves under the pointer: a `:hover` rule changes no layout.

The owner's build (2026-12-11): an answer's bubble kept its Change button out
of the flow and put it back in under the pointer, so the bubble grew and the
conversation jumped. A hover shows a fill, a colour, an outline or a thing in
room already kept for it (`visibility`, `opacity`, a layer laid over the rest);
it never makes room or takes it away.

So no rule of the UI's styles (Svelte <style> blocks and .css files under
ui/src) whose selector holds `:hover` (`:not(:hover)` too) sets a property that
sizes or places a box: display, position, width, height, margins, paddings,
gaps, flex, grid, font size and weight, line height, borders' widths, ...

Allowed, as they move nothing:
- a hover selector whose rest state is in the same list (`.a, .a:hover`): the
  rule applies the same with the pointer away;
- a rule right under a comment that starts with `steady on hover:` and says why
  (a box that keeps its size, as a dot swapped for an x in one square, or a
  layer that is out of the flow anyway).

The pointer sweep (`just ux tests/e2e/ux/hover.ts`, tests/e2e/hover.ts) checks
the same in the running app, including hovers made in code.

  python3 scripts/check_hover_steady.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
UI = "ui/src"

STYLE = re.compile(r"<style[^>]*>(.*?)</style>", re.S)
COMMENT = re.compile(r"/\*(.*?)\*/", re.S)
MARK = "__STEADY_ON_HOVER__"
RULE = re.compile(r"([^{}]+)\{([^{}]*)\}")
LAYOUT = re.compile(
    r"^(display|position|float|clear|box-sizing|top|right|bottom|left|inset(-[a-z-]+)?"
    r"|(min-|max-)?(width|height|inline-size|block-size)|aspect-ratio"
    r"|margin(-[a-z-]+)?|padding(-[a-z-]+)?|gap|row-gap|column-gap"
    r"|flex(-[a-z-]+)?|order|grid(-[a-z-]+)?|align-self|justify-self"
    r"|font|font-size|font-weight|font-family|line-height|letter-spacing|word-spacing"
    r"|white-space|text-wrap|overflow-wrap|word-break|text-indent|vertical-align"
    r"|-webkit-line-clamp|line-clamp|overflow(-[xy])?|scrollbar-gutter|content"
    r"|border-(top-|right-|bottom-|left-)?width|border(-(top|right|bottom|left))?)$"
)
# A selector list split at top-level commas.
COMMA = re.compile(r",(?![^(]*\))")


def styles(path: pathlib.Path) -> str:
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".svelte":
        text = "\n".join(STYLE.findall(text))
    return text


def steady_by_rest(selectors: list[str]) -> bool:
    """Every hover selector has its rest state in the same list."""
    plain = {re.sub(r"\s+", " ", s) for s in selectors if ":hover" not in s}
    hover = [re.sub(r"\s+", " ", s) for s in selectors if ":hover" in s]
    return all(s.replace(":hover", "") in plain for s in hover)


def moving(css: str) -> list[str]:
    """The hover rules that size or place a box, as `selector { property }`."""
    css = COMMENT.sub(lambda m: MARK if m.group(1).strip().lower().startswith("steady on hover:") else " ", css)
    found = []
    for head, body in RULE.findall(css):
        if ":hover" not in head:
            continue
        marked = MARK in head
        head = head.replace(MARK, "").strip()
        # An at-rule's head ends where the rule's selector starts.
        head = head.rsplit(";", 1)[-1].strip()
        selectors = [s.strip() for s in COMMA.split(head) if s.strip()]
        if marked or steady_by_rest(selectors):
            continue
        props = []
        for decl in body.split(";"):
            name = decl.split(":", 1)[0].strip().lower()
            if ":" in decl and LAYOUT.match(name):
                props.append(name)
        if props:
            found.append(f"{' '.join(head.split())} {{ {', '.join(props)} }}")
    return found


def findings(root: pathlib.Path = ROOT) -> list[str]:
    out = []
    for path in sorted((root / UI).rglob("*")):
        if path.suffix not in (".svelte", ".css") or "node_modules" in path.parts:
            continue
        for rule in moving(styles(path)):
            out.append(f"{path.relative_to(root).as_posix()}: {rule}")
    return out


def main() -> int:
    found = findings()
    if found:
        print("A :hover rule changes the layout, so the page jumps under the pointer:")
        for line in found:
            print(f"  {line}")
        print(
            "Show it in room kept for it (visibility, opacity, a layer over the rest), or mark a rule that "
            "keeps every box's size with a `/* steady on hover: why */` comment (scripts/check_hover_steady.py)."
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
