#!/usr/bin/env python3
"""The nightly live check's memory and report: one issue labelled
`live-claude` whose body says which Claude Code version was last checked
and which last passed.

  live_report.py last
      Print the version the issue says was last checked, passed or not
      (nothing if none): the job runs once per version, unless forced.
  live_report.py record <version> <passed|failed> [shape report file]
      Write the result into the issue body. A failure or a changed shape
      also adds a comment, which notifies the repository's watchers; a
      clean pass only edits the body, quietly.

Uses `gh api` with GH_TOKEN and GITHUB_REPOSITORY, as a workflow gives them.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

LABEL = "live-claude"
TITLE = "Live check against the newest Claude Code"


def gh(*args: str, body: dict | None = None) -> object:
    cmd = ["gh", "api", *args]
    if body is not None:
        cmd += ["--input", "-"]
    out = subprocess.run(
        cmd, input=json.dumps(body) if body is not None else None,
        capture_output=True, text=True, check=True,
    ).stdout
    return json.loads(out) if out.strip() else None


def issue() -> dict | None:
    repo = os.environ["GITHUB_REPOSITORY"]
    found = gh(f"repos/{repo}/issues?labels={LABEL}&state=all&per_page=1")
    return found[0] if found else None


def field(body: str, name: str) -> str:
    match = re.search(rf"{name}: `([^`]+)`", body)
    return match.group(1) if match else ""


def last() -> str:
    found = issue()
    return field(found.get("body") or "", "Last checked") if found else ""


def record(version: str, result: str, shape: str) -> None:
    repo = os.environ["GITHUB_REPOSITORY"]
    run = f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{repo}/actions/runs/{os.environ.get('GITHUB_RUN_ID', '')}"
    found = issue()
    passed = field(found.get("body") or "", "Last passed") if found else ""
    if passed == "none yet":
        passed = ""
    if result == "passed":
        passed = version
    body = "\n".join([
        "The nightly workflow (`.github/workflows/nightly.yml`) runs the live suite",
        "(`just agents-live record`) when a new Claude Code version is out.",
        "",
        f"Last passed: `{passed or 'none yet'}`",
        f"Last checked: `{version}`, {result} ([run]({run}))",
    ])
    if found is None:
        found = gh(f"repos/{repo}/issues", "-X", "POST",
                   body={"title": TITLE, "body": body, "labels": [LABEL]})
    else:
        gh(f"repos/{repo}/issues/{found['number']}", "-X", "PATCH", body={"body": body})
    # Longer than any run of backquotes in the text, so it cannot close
    # the block early and turn the rest into Markdown (mentions, links).
    longest = max((len(r) for r in re.findall(r"`+", shape)), default=0)
    fence = "`" * max(3, longest + 1)
    lines = []
    if result != "passed":
        lines.append(f"The live suite failed on Claude Code `{version}`: Ovra may not work with it. [Run]({run}).")
    if shape.strip():
        lines += [
            f"Sessions recorded with Claude Code `{version}` differ in shape from the committed fixtures "
            "(`crates/agent-runtime/fixtures`): record them again (`just agents-live record`) and check "
            f"what the driver must handle. [Run]({run}).",
            "", f"{fence}diff", shape.strip(), fence,
        ]
    if lines:
        gh(f"repos/{repo}/issues/{found['number']}/comments", "-X", "POST", body={"body": "\n".join(lines)})
        if found.get("state") == "closed":
            gh(f"repos/{repo}/issues/{found['number']}", "-X", "PATCH", body={"state": "open"})


def main() -> None:
    match sys.argv[1:]:
        case ["last"]:
            print(last())
        case ["record", version, result, *rest]:
            shape = Path(rest[0]).read_text() if rest and Path(rest[0]).exists() else ""
            record(version, result, shape)
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
