#!/usr/bin/env python3
"""No accent frame round a whole view: places the focus lands on are not controls.

The owner's build (2026-12-11): a green frame showed round the task's
conversation now and then. The conversation is a tab stop so arrows scroll it,
and the shared `:focus-visible` ring framed it whenever the focus came back to
it by program after a key (Esc closing a menu, a Jump, the window coming back
from another app). Headings, dialogs, approval boxes and log lines that take
the focus by program (`tabindex="-1"`) had the same ring or a local rule of
their own against it.

theme.css settles all of them in one place: an element with `tabindex="-1"`
that is no control draws no ring, and a scroll area that is a tab stop carries
`data-region` and rings only when the Tab key reached it (kit/focus-by.ts). So
in the components under ui/src:

1. An element that can be a tab stop (`tabindex` 0 or set by an expression)
   and is no control (no control tag, no widget role, no key handler of its
   own) carries `data-region`.
2. No style rule draws or takes away a focus ring (`outline`, `box-shadow`
   under `:focus` / `:focus-visible`) on such a place: `[tabindex="-1"]`, or a
   class or tag of a `tabindex="-1"` or `data-region` element of the same file.

The e2e check expectNoFrame (tests/e2e/test.ts) looks at the running app.

  python3 scripts/check_focus_regions.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
UI = "ui/src"

CONTROL_TAGS = {"a", "button", "input", "select", "textarea", "summary", "details", "iframe"}
WIDGET_ROLES = {
    "button", "link", "menuitem", "menuitemcheckbox", "menuitemradio", "option", "treeitem", "tab",
    "radio", "checkbox", "switch", "slider", "spinbutton", "textbox", "searchbox", "combobox",
    "gridcell", "row", "separator", "scrollbar", "listbox", "tree", "treegrid", "grid", "menu",
    "menubar", "tablist", "toolbar", "radiogroup", "application",
}
# What arrow keys move to with tabindex -1: theme.css keeps their ring.
ITEM_ROLES = {
    "button", "link", "menuitem", "menuitemcheckbox", "menuitemradio", "option", "treeitem", "tab",
    "radio", "checkbox", "switch", "slider", "gridcell", "row",
}
# A start tag, with `{...}` attribute values that may hold `>`.
TAG = re.compile(r"<([a-zA-Z][\w-]*)\b((?:[^>{}\"']|\"[^\"]*\"|'[^']*'|\{(?:[^{}]|\{[^{}]*\})*\})*?)/?>")
STYLE = re.compile(r"<style[^>]*>(.*?)</style>", re.S)
SCRIPT = re.compile(r"<script[^>]*>.*?</script>", re.S)
COMMENT_HTML = re.compile(r"<!--.*?-->", re.S)
COMMENT_CSS = re.compile(r"/\*.*?\*/", re.S)
RULE = re.compile(r"([^{}]+)\{([^{}]*)\}")
COMMA = re.compile(r",(?![^(]*\))")
RING = re.compile(r"(^|;)\s*(outline(-[a-z]+)?|box-shadow)\s*:", re.M)


def attr(attrs: str, name: str) -> str | None:
    found = re.search(rf"(?<![\w-]){re.escape(name)}(?:=(\"[^\"]*\"|'[^']*'|\{{(?:[^{{}}]|\{{[^{{}}]*\}})*\}}))?(?=[\s/]|$)", attrs)
    if not found:
        return None
    return (found.group(1) or "").strip("\"'")


def places(markup: str) -> tuple[list[str], set[str], set[str]]:
    """Tab stops missing `data-region`, and the classes and tags of focus places."""
    missing, classes, tags = [], set(), set()
    for m in TAG.finditer(markup):
        tag, attrs = m.group(1).lower(), m.group(2)
        tabindex = attr(attrs, "tabindex")
        if tabindex is None:
            continue
        region = attr(attrs, "data-region") is not None
        role = (attr(attrs, "role") or "").strip()
        landing = tabindex.strip() == "-1"
        if tag in CONTROL_TAGS or role in (ITEM_ROLES if landing else WIDGET_ROLES):
            continue
        # A tab stop that answers keys of its own is a control (a message with its menu key).
        if not landing and not region and attr(attrs, "onkeydown") is not None:
            continue
        if not landing and not region:
            line = markup[: m.start()].count("\n") + 1
            missing.append(f"line {line}: <{tag}> tabindex={tabindex!r}")
        if landing or region:
            cls = attr(attrs, "class") or ""
            classes.update(c for c in re.split(r"\s+", cls) if re.fullmatch(r"[\w-]+", c))
            tags.add(tag)
    return missing, classes, tags


def rings(css: str, classes: set[str], tags: set[str]) -> list[str]:
    """Rules that draw or take away a ring on a focus place."""
    css = COMMENT_CSS.sub(" ", css)
    found = []
    for head, body in RULE.findall(css):
        head = head.rsplit(";", 1)[-1].strip()
        if not RING.search(";" + body):
            continue
        for selector in COMMA.split(head):
            # The element the rule is about: the last compound.
            last = re.split(r"[\s>+~]+(?![^(]*\))", selector.strip())[-1]
            if not re.search(r":focus(-visible)?(?![\w-])", last):
                continue
            bare = re.sub(r":[\w-]+(\((?:[^()]|\([^()]*\))*\))?", "", last)
            names = set(re.findall(r"\.([\w-]+)", bare))
            tag = re.match(r"[a-zA-Z][\w-]*", bare)
            if (
                '[tabindex="-1"]' in bare
                or names & classes
                or (tag and not names and tag.group(0).lower() in tags and "[" not in bare)
            ):
                found.append(" ".join(selector.split()))
    return found


def findings(root: pathlib.Path = ROOT) -> list[str]:
    out = []
    for path in sorted((root / UI).rglob("*.svelte")):
        if "node_modules" in path.parts:
            continue
        text = path.read_text(encoding="utf-8")
        markup = COMMENT_HTML.sub(lambda m: "\n" * m.group(0).count("\n"), STYLE.sub("", SCRIPT.sub(lambda m: "\n" * m.group(0).count("\n"), text)))
        missing, classes, tags = places(markup)
        name = path.relative_to(root).as_posix()
        out += [f"{name}: {m} is a tab stop without data-region" for m in missing]
        out += [f"{name}: {r} draws its own focus ring" for r in rings("\n".join(STYLE.findall(text)), classes, tags)]
    return out


def main() -> int:
    found = findings()
    if found:
        print("A place the focus lands on that is no control frames a whole view:")
        for line in found:
            print(f"  {line}")
        print(
            "Mark a scroll area that is a tab stop with data-region and leave its ring, and the ring of a "
            'tabindex="-1" place, to theme.css (scripts/check_focus_regions.py).'
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
