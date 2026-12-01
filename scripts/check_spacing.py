#!/usr/bin/env python3
"""UI spacing comes from the scale in ui/src/shell/theme.css, not from px values.

Counts, in every UI style (Svelte <style> blocks and .css files under ui/src),
the px values in padding, margin, gap and inset that are not a hairline (0, 1 px
or 2 px) and not a token (`var(--sp-*)` and the layout tokens built on it). A
file may never gain such values: the counts in scripts/spacing-baseline.json
only go down. Areas move onto the tokens one by one (docs/design/tokens.md).

  python3 scripts/check_spacing.py           # check
  python3 scripts/check_spacing.py --update  # lower the baseline after a cleanup
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASELINE = ROOT / "scripts" / "spacing-baseline.json"
UI = "ui/src"

PROPERTY = re.compile(
    r"(?:^|[;{\s])((?:padding|margin|inset|scroll-padding|scroll-margin)(?:-[a-z-]+)?|gap|row-gap|column-gap)\s*:\s*([^;{}]+)",
    re.M,
)
PX = re.compile(r"(?<![\w.#-])-?(\d+(?:\.\d+)?)px\b")
ALLOWED = {"0", "1", "2"}
STYLE = re.compile(r"<style[^>]*>(.*?)</style>", re.S)
COMMENT = re.compile(r"/\*.*?\*/", re.S)


def styles(path: pathlib.Path) -> str:
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".svelte":
        text = "\n".join(STYLE.findall(text))
    return text


def stray(css: str) -> list[str]:
    """The declarations' px values that should be tokens, as `property: value`."""
    found = []
    for prop, value in PROPERTY.findall(COMMENT.sub("", css)):
        for number in PX.findall(value):
            if number not in ALLOWED:
                found.append(f"{prop}: {value.strip()}")
    return found


def counts(root: pathlib.Path = ROOT) -> dict[str, int]:
    result = {}
    for path in sorted((root / UI).rglob("*")):
        if path.suffix not in (".svelte", ".css") or "node_modules" in path.parts:
            continue
        n = len(stray(styles(path)))
        if n:
            result[path.relative_to(root).as_posix()] = n
    return result


def check(root: pathlib.Path = ROOT, baseline_path: pathlib.Path = BASELINE) -> bool:
    baseline = json.loads(baseline_path.read_text()) if baseline_path.exists() else {}
    ok = True
    lower = 0
    for name, n in counts(root).items():
        allowed = baseline.get(name, 0)
        if n > allowed:
            ok = False
            print(
                f"error: {name} has {n} px spacing values, {allowed} allowed; use the spacing tokens "
                f"(var(--sp-1) ... var(--sp-16), --pad-panel, --gap-island; docs/design/tokens.md):",
                file=sys.stderr,
            )
            for line in stray(styles(root / name)):
                print(f"  {line}", file=sys.stderr)
        elif n < allowed:
            lower += 1
    if lower:
        print(f"note: {lower} file(s) have fewer px spacing values than the baseline; "
              "run `python3 scripts/check_spacing.py --update`")
    return ok


def update(root: pathlib.Path = ROOT, baseline_path: pathlib.Path = BASELINE) -> None:
    """Lowers the baseline to today's counts; never raises one."""
    baseline = json.loads(baseline_path.read_text()) if baseline_path.exists() else None
    now = counts(root)
    if baseline is not None:
        now = {k: min(v, baseline.get(k, 0)) for k, v in now.items() if baseline.get(k, 0)}
    baseline_path.write_text(json.dumps(now, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    if sys.argv[1:] == ["--update"]:
        update()
    else:
        sys.exit(0 if check() else 1)
