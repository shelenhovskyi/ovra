#!/usr/bin/env python3
"""Land the current branch: rebase on dev, `just gate`, push to dev, promote main.

Usage: ship.py [--no-promote]

Threads push to `dev`, never straight to `main` (owner, 2026-12-08). CI runs
the whole suite on each batch of pushes to dev. `main` only moves to a dev
commit whose CI run passed, by fast-forward, so builds from main have passed
everything. Each ship does that step for everyone: after its own push it
moves main to the newest green dev commit, if that is ahead of main.

A push that loses the race (dev moved meanwhile) fetches, rebases and runs
the gate again; after a clean rebase the gate sees the same patch and runs
nothing, so the retry takes seconds.
"""

import argparse
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPO = "shelenhovskyi/ovra"
DEV, MAIN = "dev", "main"


def git(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(["git", *args], cwd=ROOT, check=check, capture_output=True, text=True)


def say(text: str) -> None:
    print(f"ship: {text}", flush=True)


def is_ancestor(a: str, b: str) -> bool:
    return git("merge-base", "--is-ancestor", a, b, check=False).returncode == 0


def land() -> bool:
    for attempt in range(1, 5):
        git("fetch", "-q", "origin", DEV, MAIN)
        if git("rebase", f"origin/{DEV}", check=False).returncode != 0:
            git("rebase", "--abort", check=False)
            say(f"rebase on origin/{DEV} has conflicts: resolve them (git rebase origin/{DEV}), then ship again")
            return False
        # A push straight to main (before dev existed, or by hand) would keep
        # main from fast-forwarding to dev later: bring it into dev too.
        if not is_ancestor(f"origin/{MAIN}", "HEAD"):
            if git("merge", "--no-edit", f"origin/{MAIN}", check=False).returncode != 0:
                git("merge", "--abort", check=False)
                say(f"origin/{MAIN} has commits dev lacks that conflict: merge origin/{MAIN} by hand, then ship again")
                return False
        if subprocess.run([sys.executable, str(ROOT / "scripts" / "gate.py"), "--base", f"origin/{DEV}"], cwd=ROOT).returncode:
            return False
        if git("push", "origin", f"HEAD:{DEV}", check=False).returncode == 0:
            say(f"pushed {git('rev-parse', '--short', 'HEAD').stdout.strip()} to {DEV}")
            return True
        say(f"{DEV} moved while the gate ran (try {attempt}); rebasing again")
    say(f"could not push to {DEV} after 4 tries")
    return False


def green_dev_commits() -> list[str]:
    """Dev commits whose CI run passed, newest first."""
    out = subprocess.run(
        ["gh", "api", f"repos/{REPO}/actions/workflows/ci.yml/runs?branch={DEV}&status=success&per_page=20"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if out.returncode != 0:
        say(f"cannot read CI runs ({out.stderr.strip()[:200]}); main not moved")
        return []
    return [r["head_sha"] for r in json.loads(out.stdout)["workflow_runs"]]


def promote(green=green_dev_commits) -> None:
    git("fetch", "-q", "origin", DEV, MAIN)
    for sha in green():
        if git("cat-file", "-e", sha, check=False).returncode != 0:
            continue
        if not is_ancestor(sha, f"origin/{DEV}"):
            continue  # a run of a commit dev no longer holds
        if is_ancestor(sha, f"origin/{MAIN}"):
            say(f"{MAIN} already holds the newest green {DEV} commit")
            return
        if not is_ancestor(f"origin/{MAIN}", sha):
            say(f"{MAIN} has commits {DEV} lacks; it moves after the next ship brings them into {DEV}")
            return
        if git("push", "origin", f"{sha}:refs/heads/{MAIN}", check=False).returncode == 0:
            say(f"moved {MAIN} to {sha[:7]}, the newest {DEV} commit that passed CI")
        else:
            say(f"{MAIN} moved meanwhile; the next ship tries again")
        return
    say(f"no green {DEV} commit ahead of {MAIN} yet")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-promote", action="store_true", help="push to dev only")
    args = ap.parse_args()
    if git("status", "--porcelain", "--untracked-files=no").stdout.strip():
        say("commit or stash your changes first")
        return 1
    if not land():
        return 1
    if not args.no_promote:
        promote()
    return 0


if __name__ == "__main__":
    sys.exit(main())
