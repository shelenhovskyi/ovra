"""Removes Cargo build output that no build has used for a week.

Cargo never deletes a unit it no longer builds: every toolchain update,
feature set or profile change leaves a full copy behind, and a checkout's
target folder grows by tens of gigabytes a month. A unit here is one folder
of build output (`build/<package>/<hash>`, `incremental/<crate>-<hash>`,
`.fingerprint/<package>-<hash>`); Cargo reads a unit's fingerprint on every
build that needs it, so its newest access time says when it was last used.
Where the file system keeps no access times, the modification time stands
in, and a unit used but unchanged for a week is built again once.

Runs at most once a day; `--now` skips that wait.
"""

import os
import pathlib
import shutil
import sys
import time

DAY = 24 * 60 * 60
KEEP_DAYS = 7
STAMP = ".ovra-pruned"
UNIT_PARENTS = ("build", "incremental", ".fingerprint")


def is_hash(name):
    return len(name) == 16 and all(c in "0123456789abcdef" for c in name)


def units(target):
    """Each unit folder in every profile of `target`, including per-triple ones."""
    for parent in UNIT_PARENTS:
        for parent_dir in [*target.glob(f"*/{parent}"), *target.glob(f"*/*/{parent}")]:
            if parent_dir.parent.name in UNIT_PARENTS or parent_dir.is_symlink() or not parent_dir.is_dir():
                continue
            for entry in parent_dir.iterdir():
                if entry.is_symlink() or not entry.is_dir():
                    continue
                inner = [e for e in entry.iterdir() if e.is_dir() and is_hash(e.name)]
                if parent == "build" and inner:
                    yield from inner
                else:
                    yield entry


def used_since(unit, cutoff):
    for dirpath, _, files in os.walk(unit):
        for name in files:
            try:
                st = os.lstat(os.path.join(dirpath, name))
            except OSError:
                continue
            if max(st.st_atime, st.st_mtime) >= cutoff:
                return True
    return False


def prune(target, now, keep_days=KEEP_DAYS):
    """Removes the stale units of `target`; returns the bytes freed."""
    cutoff = now - keep_days * DAY
    freed = 0
    for unit in list(units(target)):
        if used_since(unit, cutoff):
            continue
        for dirpath, _, files in os.walk(unit):
            for name in files:
                try:
                    freed += os.lstat(os.path.join(dirpath, name)).st_size
                except OSError:
                    pass
        shutil.rmtree(unit, ignore_errors=True)
    return freed


def main(argv):
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or pathlib.Path(__file__).resolve().parent.parent / "target")
    if not target.is_dir():
        return 0
    stamp = target / STAMP
    now = time.time()
    if "--now" not in argv and stamp.exists() and now - stamp.stat().st_mtime < DAY:
        return 0
    freed = prune(target, now)
    stamp.touch()
    if freed >= 1 << 30:
        print(f"prune_target: removed {freed / (1 << 30):.1f} GB of build output unused for {KEEP_DAYS} days")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
