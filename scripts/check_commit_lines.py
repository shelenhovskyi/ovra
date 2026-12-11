#!/usr/bin/env python3
"""Fail a commit message of a change that runs (feat, fix, perf, refactor)
unless its body says what it does to speed and what could go wrong.

Two lines, each with words after the colon (from Orca's PR template):

    Performance: none, it only adds a label. / Performance: one fewer scan per keystroke.
    Risk: low; revert this commit to back out. / Risk: the task list may ...

Docs, tests, chores, CI and build commits are left alone, and so are
merge, revert, fixup and squash commits.

Usage: check_commit_lines.py <commit message file>
"""

import re
import sys

NEEDS = re.compile(r"^(feat|fix|perf|refactor)(\([^)]*\))?!?: ")
SKIP = re.compile(r"^(Merge|Revert|fixup!|squash!|amend!)")
LINES = ("Performance", "Risk")


def problems(message):
    """What the message lacks, as lines to print; empty when it is fine."""
    text = "\n".join(line for line in message.splitlines() if not line.startswith("#"))
    subject = text.strip().splitlines()[0] if text.strip() else ""
    if SKIP.match(subject) or not NEEDS.match(subject):
        return []
    return [
        f"commit message: add a `{name}: ...` line to the body (CLAUDE.md, Rules)"
        for name in LINES
        if not re.search(rf"^{name}: *\S", text, re.MULTILINE)
    ]


def main(argv):
    with open(argv[1], encoding="utf-8") as f:
        found = problems(f.read())
    for line in found:
        print(line, file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
