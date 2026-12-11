#!/usr/bin/env python3
"""Fail when the documents every agent reads point at things that moved.

Six checks, all on text only (well under a second):

1. Amendments link back. An ADR that amends or supersedes another ADR or a
   spec (an `- Amends:` or `- Supersedes:` field in its header, or an
   `## Amends` section) must be named in the target's header, in an item
   that says "Amended by" or "Superseded by". The header is everything
   above the first `## ` heading, so a reader sees it before the old text.
2. ADR numbers exist. Every "ADR NNNN" in the agent-read documents, the
   ADRs and the specs names a file in `docs/adr/`.
3. The ADR index (`docs/adr/README.md`) links every ADR and names its
   amenders.
4. Paths exist, and the crate map is whole. Every repository path in
   backticks in the agent-read documents exists (globs and placeholders
   are skipped), and `docs/architecture.md` names every crate in
   `crates/`. The pages under `docs/agents/` count as agent-read.
5. No orphan agent page. Every page under `docs/agents/` is named in
   `CLAUDE.md`, the only file every agent is sure to read.
6. The journey list is the tagged tests. The e2e tests tagged `@journey`
   are exactly the ones listed under `## Journeys` in `docs/testing.md`,
   so the few flows that must never break are named in one place.

Usage: check_docs.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ADR_DIR = "docs/adr"
SPEC_DIR = "docs/specs"
# What CLAUDE.md tells every agent to read, and what it reads beside it.
AGENT_READ = [
    "CLAUDE.md",
    "AGENTS.md",
    "docs/architecture.md",
    "docs/glossary.md",
    "docs/vision.md",
    "docs/testing.md",
    "docs/roadmap-next.md",
]
# The pages CLAUDE.md sends an agent to before a kind of change.
AGENT_READ_DIR = "docs/agents"
ARCHITECTURE = "docs/architecture.md"
# Build output a document may name that a fresh checkout lacks.
BUILT = ("ui/dist", "target")
TOP_DIRS = (
    "crates/",
    "ui/",
    "app/",
    "docs/",
    "scripts/",
    "tests/",
    "site/",
    "agents/",
    ".github/",
    ".config/",
    ".claude/",
)

# An ADR number: four digits starting with 0, not part of a date.
ADR_NO = re.compile(r"(?<![\d-])(0\d{3})(?![\d-])")
ADR_REF = re.compile(r"\bADRs? ((?:0\d{3})(?:(?:,| and| or|, and) 0\d{3})*)")
TICKED = re.compile(r"`([^`\n]+)`")
AMEND_FIELD = re.compile(r"^- (Amends|Supersedes)\b", re.IGNORECASE)
AMEND_SECTION = re.compile(r"^## (Amends|Supersedes)\b", re.IGNORECASE)
BACK = re.compile(r"(amended|superseded) by", re.IGNORECASE)


def header(text):
    """The lines above the first `## ` heading."""
    lines = []
    for line in text.splitlines():
        if line.startswith("## "):
            break
        lines.append(line)
    return lines


def items(lines):
    """Header lines grouped into items: a bullet, a quote or a paragraph
    with its indented continuation lines."""
    out = []
    for line in lines:
        starts = line.startswith(("- ", "> ", "#")) or (out and out[-1] == "")
        if not line.strip():
            out.append("")
        elif starts or not out:
            out.append(line)
        else:
            out[-1] += " " + line.strip()
    return [item for item in out if item]


def amended_targets(text):
    """What an ADR amends or supersedes: (ADR numbers, spec paths)."""
    chunks = []
    for item in items(header(text)):
        if AMEND_FIELD.match(item):
            chunks.append(item)
    section = None
    for line in text.splitlines():
        if line.startswith("## "):
            section = [] if AMEND_SECTION.match(line) else None
            if section is not None:
                chunks.append(section)
            continue
        if section is not None:
            section.append(line)
    adrs, specs = set(), set()
    for chunk in chunks:
        body = chunk if isinstance(chunk, str) else "\n".join(chunk)
        adrs.update(ADR_NO.findall(TICKED.sub("", body)))
        for ticked in TICKED.findall(body):
            if ticked.endswith(".md"):
                specs.add(ticked if "/" in ticked else f"{SPEC_DIR}/{ticked}")
    return adrs, specs


def back_marks(text):
    """ADR numbers the header names in an "Amended by" or "Superseded by"
    item."""
    found = set()
    for item in items(header(text)):
        match = BACK.search(item)
        if match:
            found.update(ADR_NO.findall(item[match.start() :]))
    return found


def adr_files(root):
    """ADR number to its path, relative to `root`."""
    out = {}
    for path in sorted((root / ADR_DIR).glob("[0-9][0-9][0-9][0-9]-*.md")):
        out[path.name[:4]] = path.relative_to(root).as_posix()
    return out


def check_amendments(root, adrs):
    errors = []
    for number, rel in adrs.items():
        text = (root / rel).read_text(encoding="utf-8")
        targets, specs = amended_targets(text)
        for target in sorted(targets - {number}):
            if target not in adrs:
                errors.append(f"{rel}: amends ADR {target}, which does not exist")
            elif number not in back_marks((root / adrs[target]).read_text(encoding="utf-8")):
                errors.append(
                    f"{adrs[target]}: no 'Amended by: ADR {number}' in its header "
                    f"({rel} amends it)"
                )
        for spec in sorted(specs):
            path = root / spec
            if not path.is_file():
                errors.append(f"{rel}: amends {spec}, which does not exist")
            elif number not in back_marks(path.read_text(encoding="utf-8")):
                errors.append(
                    f"{spec}: no 'Amended by ADR {number}' in its header ({rel} amends it)"
                )
    return errors


def check_adr_numbers(root, adrs, files):
    errors = []
    for rel in files:
        text = (root / rel).read_text(encoding="utf-8")
        for match in ADR_REF.finditer(text):
            for number in ADR_NO.findall(match.group(1)):
                if number not in adrs:
                    line = text.count("\n", 0, match.start()) + 1
                    errors.append(f"{rel}:{line}: ADR {number} does not exist")
    return errors


def repo_path(ticked):
    """The repository path a backticked token names, or None."""
    token = ticked.split(" ")[0].rstrip(".,:;)")
    if not token.startswith(TOP_DIRS) or "://" in token:
        return None
    if any(c in token for c in "*<>{}$…") or "NNNN" in token or "..." in token:
        return None
    path = token.split("#")[0].split(":")[0].rstrip("/")
    return None if path.startswith(BUILT) else path


def check_paths(root, files):
    errors = []
    for rel in files:
        text = (root / rel).read_text(encoding="utf-8")
        for match in TICKED.finditer(text):
            path = repo_path(match.group(1))
            if path and not (root / path).exists():
                line = text.count("\n", 0, match.start()) + 1
                errors.append(f"{rel}:{line}: `{path}` does not exist")
    return errors


def check_adr_index(root, adrs):
    index = f"{ADR_DIR}/README.md"
    text = (root / index).read_text(encoding="utf-8")
    rows = {}
    for line in text.splitlines():
        match = re.match(r"- \[(0\d{3})\]\(([^)]+)\)(.*)", line)
        if match:
            rows[match.group(1)] = (match.group(2), match.group(3))
    errors = []
    for number, rel in adrs.items():
        name = rel.rsplit("/", 1)[1]
        if number == "0000":
            continue
        if number not in rows or rows[number][0] != name:
            errors.append(f"{index}: does not link {name}")
            continue
        amenders = back_marks((root / rel).read_text(encoding="utf-8")) - {number}
        missing = sorted(a for a in amenders if a not in ADR_NO.findall(rows[number][1]))
        if missing:
            errors.append(f"{index}: the line for {number} does not name its amender(s) {', '.join(missing)}")
    return errors


def check_crate_map(root):
    text = (root / ARCHITECTURE).read_text(encoding="utf-8")
    errors = []
    for crate in sorted(p.name for p in (root / "crates").iterdir() if (p / "Cargo.toml").is_file()):
        if f"`crates/{crate}`" not in text:
            errors.append(f"{ARCHITECTURE}: the crate map does not name `crates/{crate}`")
    return errors


def check_agent_pages(root):
    """Every page under docs/agents/ is named in CLAUDE.md, so no agent rule
    sits in a page no agent is sent to."""
    claude = root / "CLAUDE.md"
    text = claude.read_text(encoding="utf-8") if claude.is_file() else ""
    return [
        f"CLAUDE.md does not name `{rel}`"
        for rel in sorted(p.relative_to(root).as_posix() for p in (root / AGENT_READ_DIR).glob("*.md"))
        if f"`{rel}`" not in text
    ]


TESTING = "docs/testing.md"
E2E_SPECS = "tests/e2e/specs"
JOURNEY_TEST = re.compile(r'\btest\(\s*"((?:[^"\\]|\\.)*)"\s*,\s*\{[^}]*"@journey"')
JOURNEY_LINE = re.compile(r'^- `([^`]+)`: "((?:[^"\\]|\\.)*)"')


def check_journeys(root):
    """The `@journey` e2e tests and the list in docs/testing.md agree."""
    tagged = set()
    for spec in sorted((root / E2E_SPECS).glob("*.spec.ts")):
        rel = spec.relative_to(root).as_posix()
        tagged |= {(rel, title) for title in JOURNEY_TEST.findall(spec.read_text(encoding="utf-8"))}
    page = root / TESTING
    text = page.read_text(encoding="utf-8") if page.is_file() else ""
    section = text.split("\n## Journeys\n", 1)[1].split("\n## ", 1)[0] if "\n## Journeys\n" in text else ""
    listed = {m.groups() for m in map(JOURNEY_LINE.match, section.splitlines()) if m}
    return [f"{rel}: the journey \"{t}\" is not listed under ## Journeys in {TESTING}" for rel, t in sorted(tagged - listed)] + [
        f"{TESTING}: the journey \"{t}\" is not a test tagged @journey in {rel}" for rel, t in sorted(listed - tagged)
    ]


def check(root):
    adrs = adr_files(root)
    agent_read = [rel for rel in AGENT_READ if (root / rel).is_file()]
    agent_read += sorted(p.relative_to(root).as_posix() for p in (root / AGENT_READ_DIR).glob("*.md"))
    numbered = agent_read + list(adrs.values())
    numbered += sorted(p.relative_to(root).as_posix() for p in (root / SPEC_DIR).glob("*.md"))
    return (
        check_amendments(root, adrs)
        + check_adr_numbers(root, adrs, numbered)
        + check_adr_index(root, adrs)
        + check_paths(root, agent_read)
        + check_crate_map(root)
        + check_agent_pages(root)
        + check_journeys(root)
    )


def main():
    errors = check(ROOT)
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        print(
            f"check_docs: {len(errors)} stale reference(s); fix the document "
            "(an amended ADR or spec names its amender in its header).",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
