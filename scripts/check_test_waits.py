#!/usr/bin/env python3
"""Fail on `yield_now` outside the test waits of `ovra_services::fakes::wait`.

A test that waits for other tasks by a count of scheduler turns
(`for _ in 0..N { yield_now().await }`) passes on an idle machine and fails
on a loaded one, where the work behind it (a blocking thread, a process,
git) is slower: a push test failed so after 10 000 turns (2026-12-11). An
open-ended `while !done { yield_now }` hangs until the runner kills it and
names nothing. So every wait goes through the wait module: `until` and its
kin look at the condition and fail after a real deadline naming it;
`settle` and `stays` are the named way to check that something does NOT
happen, and `a_turn` steps two joined futures in a known order. This
reads every `.rs` file under crates/, tests/, app/ and fuzz/, leaves out
`//` comments, and names each `yield_now` left outside the files below.
Usage: check_test_waits.py
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIRS = ("crates", "tests", "app", "fuzz")
YIELD = re.compile(r"\byield_now\b")
STRING = re.compile(r'"(?:[^"\\]|\\.)*"')

# Files that may yield, and why. Keep this list short.
ALLOWED = {
    "crates/services/src/fakes/wait.rs": "the test waits themselves",
}


def yields(text):
    """The 1-based line of each `yield_now` in `text` (a call, an import, an
    alias's source), comments and string contents left out."""
    found = []
    for number, line in enumerate(text.splitlines(), 1):
        code = STRING.sub('""', line).split("//", 1)[0]
        if YIELD.search(code):
            found.append(number)
    return found


def main():
    found = []
    for top in DIRS:
        for path in sorted((ROOT / top).rglob("*.rs")):
            name = path.relative_to(ROOT).as_posix()
            if "/target/" in f"/{name}" or name in ALLOWED:
                continue
            for line in yields(path.read_text(encoding="utf-8")):
                found.append(f"{name}:{line}")
    if found:
        print(
            "Wait through ovra_services::fakes::wait (until, until_some, until_async, until_some_async,"
            " until_blocking; settle or stays to check that nothing happens; a_turn to interleave),"
            " not by yield_now:"
        )
        for where in found:
            print(f"  {where}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
