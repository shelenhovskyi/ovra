#!/usr/bin/env python3
"""The check before a push to main: only what the change can break.

Usage: gate.py [--plan] [--base REF]

Reads the files changed since the branch left origin/dev (commits, staged,
unstaged and new files), and runs the checks and tests those files reach:

- Rust: clippy on the changed crates and every crate that depends on them
  (so a changed API that breaks a dependent fails here), and the tests of
  the changed crates. The same crates are also checked for Windows
  (`cargo check --tests` for x86_64-pc-windows-gnu with warnings as
  errors, as CI builds): a Unix-only helper or import used to break the
  Windows build only after a push. It needs the Rust target and mingw-w64,
  which cloud sessions install at start; elsewhere the gate says it skipped. Dependents' tests run in CI: compiling every test
  binary after a core change took 5 of the gate's 12 minutes.
- UI: biome on the changed files, svelte-check, and the Vitest files that
  import a changed file (`vitest --changed`).
- e2e: the specs mapped to the changed areas in tests/e2e/areas.json. Specs
  tagged @look (layout, widths, overlap) run only when the change touches
  how things look (CSS, a <style> block, class names, ui/src/kit). Specs
  tagged @extra (timing-dependent: scrolling while text streams) never run
  here: `just e2e-extra` runs them on demand, CI runs them without failing.
- Lint tools that only read manifests (cargo-deny, machete, knip) run when
  their inputs changed; the repo rules (English, crate graph, names,
  spacing, first script, markup escapes) always run, they take a second.

The full suite (`just test && just e2e && just lint`) and the time budgets run
in CI on each batch of pushes to main. A pass is remembered by the change's
patch id: after a rebase that did not change the patch, the gate says so and
runs nothing. Gates of one repository run one at a time (agents in their own
copies share it and the machine): a second gate waits for the first, as two
at once slow each other down and make timing-dependent tests fail. `--plan`
prints what would run and stops.
"""

import argparse
import contextlib
import fnmatch
import json
import pathlib
import re
import shlex
import shutil
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
AREAS = ROOT / "tests" / "e2e" / "areas.json"
STAMP = ROOT / "target" / "gate" / "passed"

# Files whose change reaches every Rust crate.
WINDOWS = "x86_64-pc-windows-gnu"
RUST_ALL = ["Cargo.toml", "Cargo.lock", ".cargo/*", "rust-toolchain*", ".config/nextest.toml", "clippy.toml", "rustfmt.toml"]
# Files outside a crate that a crate builds in (`include_str!`): the user
# guide (`ovra-core`'s guide) and the role prompts.
BUILT_IN = {
    "ovra-core": ["docs/guide/*", "agents/roles/*"],
    "ovra-agent-runtime": ["agents/roles/*"],
}
# Files whose change reaches every UI test.
UI_ALL = ["ui/package.json", "ui/vite.config.ts", "ui/tsconfig.json", "ui/src/test-setup.ts", "ui/src/test-runner.ts", "pnpm-lock.yaml", "package.json"]
# Files whose change reaches every e2e spec (look ones included).
E2E_ALL = ["tests/e2e/*.ts", "tests/e2e/package.json", "pnpm-lock.yaml"]


@contextlib.contextmanager
def one_at_a_time(lock: pathlib.Path, waiting):
    """Hold `lock` (an exclusive file lock) while the block runs; when another
    holder has it, call `waiting()` once and wait. Without `fcntl` (Windows)
    gates run side by side, as before."""
    try:
        import fcntl
    except ImportError:
        yield
        return
    with open(lock, "a") as f:
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            waiting()
            fcntl.flock(f, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(f, fcntl.LOCK_UN)


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True, text=True).stdout


def matches(path: str, patterns: list[str]) -> bool:
    """Glob match where `*` stays inside one path segment."""
    parts = path.split("/")
    for pattern in patterns:
        pp = pattern.split("/")
        if len(pp) == len(parts) and all(fnmatch.fnmatch(a, b) for a, b in zip(parts, pp)):
            return True
    return False


def changed_files(base: str) -> list[str]:
    names = set(git("diff", "--name-only", base).split())
    names |= set(git("ls-files", "--others", "--exclude-standard").split())
    return sorted(names)


def crate_graph() -> tuple[dict[str, str], dict[str, set[str]]]:
    """Crate directories by name, and each crate's workspace dependents."""
    meta = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )
    dirs, users = {}, {}
    for pkg in meta["packages"]:
        rel = str(pathlib.Path(pkg["manifest_path"]).parent.relative_to(ROOT))
        dirs[pkg["name"]] = rel
        users.setdefault(pkg["name"], set())
    for pkg in meta["packages"]:
        for dep in pkg["dependencies"]:
            if dep.get("path") and dep["name"] in users:
                users[dep["name"]].add(pkg["name"])
    return dirs, users


def look_changed(files: list[str], diff_of) -> bool:
    """Whether the change touches how the UI looks, not only what it does."""
    for f in files:
        if not f.startswith("ui/"):
            continue
        if f.endswith(".css") or f.startswith(("ui/src/kit/", "ui/src/look/")) or f.endswith(".html"):
            return True
        if f.endswith(".svelte"):
            text = diff_of(f)
            if re.search(r"^[+-].*(class[=:]|style[=:]|<style|--[a-z-]+:)", text, re.M):
                return True
            if _in_style_block(text):
                return True
    return False


def _in_style_block(diff: str) -> bool:
    """A changed line between a hunk header inside <style> and its end.

    Diffs are read with the whole file as context (-U99999), so a hunk starts
    at the file's top and the <style> tag is in it.
    """
    inside = False
    for line in diff.splitlines():
        body = line[1:] if line[:1] in "+- " else ""
        if "<style" in body:
            inside = True
        if inside and line[:1] in "+-" and not line.startswith(("+++", "---")):
            return True
        if "</style>" in body:
            inside = False
    return False


def plan(files: list[str], dirs: dict[str, str], users: dict[str, set[str]], areas: dict, look: bool) -> dict:
    """What to run for these changed files."""
    out = {
        "fmt": False,
        "clippy": set(),
        "clippy_app": False,
        "windows": set(),
        "nextest": set(),
        "biome": [],
        "svelte_check": False,
        "vitest": None,  # None: none, "changed": related files, "all"
        "e2e": set(),
        "e2e_look": look,
        "deny": False,
        "machete": False,
        "knip": False,
        "scripts": False,
    }
    rust_all = any(matches(f, RUST_ALL) for f in files)
    by_dir = sorted(dirs.items(), key=lambda kv: -len(kv[1]))
    changed_crates = set()
    for f in files:
        for name, d in by_dir:
            if f.startswith(d + "/"):
                changed_crates.add(name)
                break
    for name, patterns in BUILT_IN.items():
        if name in dirs and any(matches(f, patterns) for f in files):
            changed_crates.add(name)
    if rust_all:
        changed_crates = set(dirs)
    if any(f.endswith(".rs") for f in files) or changed_crates:
        out["fmt"] = True
    # Tests: changed crates and everything that depends on them.
    todo = list(changed_crates)
    reach = set()
    while todo:
        c = todo.pop()
        if c in reach:
            continue
        reach.add(c)
        todo.extend(users.get(c, ()))
    out["nextest"] = set(changed_crates)
    out["clippy"] = {c for c in reach if c != "ovra-app"}
    out["clippy_app"] = "ovra-app" in reach
    out["windows"] = set(out["clippy"])
    out["deny"] = any(matches(f, ["Cargo.lock", "deny.toml"]) or f.endswith("Cargo.toml") for f in files)
    out["machete"] = any(f.endswith("Cargo.toml") for f in files)

    web = [f for f in files if re.search(r"\.(ts|js|mjs|json|svelte|css)$", f) and not f.startswith(("site/", "docs/"))]
    out["biome"] = [f for f in web if (ROOT / f).exists()]
    ui = [f for f in files if f.startswith("ui/")]
    if ui:
        out["svelte_check"] = any(re.search(r"\.(ts|svelte)$", f) for f in ui)
        out["vitest"] = "all" if any(matches(f, UI_ALL) for f in files) else "changed"
    elif any(matches(f, UI_ALL) for f in files):
        out["vitest"] = "all"
    out["knip"] = any(f.endswith("package.json") or re.search(r"^(ui|tests)/.*\.(ts|svelte)$", f) for f in files)
    out["scripts"] = any(f.startswith("scripts/") and f.endswith(".py") for f in files)

    # e2e specs by area.
    specs = set()
    if any(matches(f, E2E_ALL) for f in files):
        specs.add("*")
        out["e2e_look"] = True
    for f in files:
        m = re.match(r"tests/e2e/specs/([\w-]+)\.spec\.ts$", f)
        if m:
            specs.add(m.group(1))
            out["e2e_look"] = True
            continue
        if f.startswith("ui/") and re.search(r"\.test\.ts$|\.test\.svelte\.ts$", f):
            continue
        for prefix, names in areas["paths"].items():
            if f.startswith(prefix):
                specs.update(names)
                break
        else:
            if f.startswith("ui/src/") and not f.endswith((".md",)):
                specs.update(areas["unmapped_ui"])
    # A crate's own specs only: a change to ovra-core reaches every crate's
    # Rust tests, but its user-visible flows are the core's own list.
    for c in changed_crates:
        specs.update(areas["crates"].get(c, []))
    out["e2e"] = specs
    return out


def describe(p: dict) -> list[str]:
    lines = []
    if p["fmt"]:
        lines.append("rustfmt")
    if p["clippy"]:
        lines.append(f"clippy: {len(p['clippy'])} crates ({', '.join(sorted(p['clippy']))})")
    if p["clippy_app"]:
        lines.append("clippy: ovra-app")
    if p["windows"]:
        ready = "" if windows_ready() else " (skipped here: needs `rustup target add x86_64-pc-windows-gnu` and mingw-w64)"
        lines.append(f"Windows build check: {len(p['windows'])} crates{ready}")
    if p["nextest"]:
        lines.append(f"Rust tests: {len(p['nextest'])} crates ({', '.join(sorted(p['nextest']))})")
    if p["biome"]:
        lines.append(f"biome: {len(p['biome'])} files")
    if p["svelte_check"]:
        lines.append("svelte-check")
    if p["vitest"]:
        lines.append(f"UI tests: {'all' if p['vitest'] == 'all' else 'files that import a changed file'}")
    if p["e2e"]:
        which = "all" if "*" in p["e2e"] else ", ".join(sorted(p["e2e"]))
        lines.append(f"e2e: {which}{'' if p['e2e_look'] else ' (without @look)'}")
    for k in ("deny", "machete", "knip"):
        if p[k]:
            lines.append(f"cargo-{k}" if k != "knip" else "knip")
    if p["scripts"]:
        lines.append("scripts unit tests")
    lines.append("repo rules (English, crate graph, names, spacing, first script, markup escapes, test waits, docs)")
    return lines


def windows_ready() -> bool:
    """Whether this machine can build for Windows: the Rust target and a mingw C compiler."""
    if shutil.which("x86_64-w64-mingw32-gcc") is None:
        return False
    out = subprocess.run(["rustup", "target", "list", "--installed"], cwd=ROOT, capture_output=True, text=True)
    return WINDOWS in out.stdout.split()


def steps(p: dict, base: str) -> list[list[str]]:
    run: list[list[str]] = [
        ["scripts/check-english.sh"],
        ["python3", "scripts/check_crate_graph.py"],
        ["python3", "scripts/check_case_names.py"],
        ["python3", "scripts/check_spacing.py"],
        ["python3", "scripts/check_hover_steady.py"],
        ["python3", "scripts/check_first_script.py"],
        ["python3", "scripts/check_drag.py"],
        ["python3", "scripts/check_markup_escapes.py"],
        ["python3", "scripts/check_test_waits.py"],
        ["python3", "scripts/check_vi_mock.py"],
        ["python3", "scripts/check_test_marks.py"],
        ["python3", "scripts/check_docs.py"],
    ]
    if p["fmt"]:
        run.append(["cargo", "fmt", "--all", "--check"])
    if p["biome"]:
        run.append(["pnpm", "exec", "biome", "check", "--no-errors-on-unmatched", *p["biome"]])
    if p["clippy"]:
        pk = [a for c in sorted(p["clippy"]) for a in ("-p", c)]
        run.append(["cargo", "clippy", *pk, "--all-targets", "--all-features", "--", "-D", "warnings"])
    if p["clippy_app"]:
        run.append(["cargo", "clippy", "-p", "ovra-app", "--all-targets", "--", "-D", "warnings"])
    if p["windows"] and windows_ready():
        pk = [a for c in sorted(p["windows"]) for a in ("-p", c)]
        run.append(["env", "RUSTFLAGS=-D warnings", "cargo", "check", "--target", WINDOWS, "--tests", *pk])
    if p["svelte_check"]:
        run.append(["pnpm", "--filter", "@ovra/ui", "check"])
    if p["vitest"] == "all":
        run.append(["pnpm", "--filter", "@ovra/ui", "exec", "vitest", "run"])
    elif p["vitest"] == "changed":
        run.append(["pnpm", "--filter", "@ovra/ui", "exec", "vitest", "run", "--changed", base, "--passWithNoTests"])
    if p["nextest"]:
        pk = [a for c in sorted(p["nextest"]) for a in ("-p", c)]
        run.append(["cargo", "nextest", "run", *pk, "--all-features", "--no-tests=pass"])
    if p["scripts"]:
        run.append(["python3", "-B", "-m", "unittest", "discover", "-s", "scripts"])
    if p["deny"]:
        run.append(["cargo", "deny", "check"])
    if p["machete"]:
        run.append(["cargo", "machete"])
    if p["knip"]:
        run.append(["pnpm", "exec", "knip"])
    if p["e2e"]:
        run.append(["just", "build-headless"])
        args = ["pnpm", "--filter", "@ovra/e2e", "exec", "playwright", "test"]
        if "*" not in p["e2e"]:
            args += [f"specs/{s}.spec.ts" for s in sorted(p["e2e"])]
        args += ["--grep-invert", "@extra|@look" if not p["e2e_look"] else "@extra"]
        run.append(args)
    return run


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print what would run and stop")
    ap.add_argument("--base", help="default: origin/dev, or origin/main where there is no dev")
    args = ap.parse_args()
    if not args.base:
        has_dev = subprocess.run(["git", "rev-parse", "-q", "--verify", "origin/dev"], cwd=ROOT, capture_output=True)
        args.base = "origin/dev" if has_dev.returncode == 0 else "origin/main"

    base = git("merge-base", "HEAD", args.base).strip()
    files = changed_files(base)
    if not files:
        print("gate: nothing changed since", args.base)
        return 0
    patch = subprocess.run(
        ["git", "patch-id", "--stable"], cwd=ROOT, input=git("diff", base), capture_output=True, text=True
    ).stdout.split(" ")[0]
    if not args.plan and STAMP.exists() and STAMP.read_text().strip() == patch:
        print("gate: these changes already passed (same patch after the rebase); nothing to run.")
        return 0

    dirs, users = crate_graph()
    areas = json.loads(AREAS.read_text())
    p = plan(files, dirs, users, areas, look_changed(files, lambda f: git("diff", "-U99999", base, "--", f)))
    print(f"gate: {len(files)} changed files since {args.base}; runs:")
    for line in describe(p):
        print("  -", line)
    if args.plan:
        return 0
    lock = pathlib.Path(git("rev-parse", "--path-format=absolute", "--git-common-dir").strip()) / "ovra-gate.lock"
    with one_at_a_time(lock, lambda: print("gate: waits for another gate of this repository to end", flush=True)):
        started = time.monotonic()
        for cmd in steps(p, base):
            print("\n$", shlex.join(cmd), flush=True)
            if subprocess.run(cmd, cwd=ROOT).returncode != 0:
                print(f"\ngate: failed at `{shlex.join(cmd)}` after {time.monotonic() - started:.0f} s")
                return 1
    STAMP.parent.mkdir(parents=True, exist_ok=True)
    STAMP.write_text(patch + "\n")
    print(f"\ngate: passed in {time.monotonic() - started:.0f} s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
