#!/usr/bin/env python3
"""Fail when a test suite, or a single test, is slower than its budget.

Usage: check_test_budgets.py SUITE [SUITE...]   (suites: rust, ui, ui-budget, e2e, e2e-parallel, e2e-webkit)
Budgets live in scripts/test-budgets.json. Always prints the slowest tests so
growth is visible before it becomes a failure. The rust and ui suites are
measured in CPU time per test, so load from other work on the machine does not
fail them: rust from target/nextest/<profile>/cpu/<run>.tsv (written by
scripts/test-cpu.sh, a nextest wrapper script), ui from `meta.cpuMs` (written
by ui/src/test-setup.ts). The e2e suite is measured in wall time. A budget
with `reports` takes each test's median over several runs (ui-budget), and a
`warn_only` budget only warns (ui, e2e-parallel, e2e-webkit): `strict` names the recipe
that checks it for real. A `whole_run` budget (e2e-parallel, e2e-webkit) holds the run's
own duration, not the sum of its tests. A budget with `less_start` counts each test's CPU
time less what starting an empty process costs on this machine (rust: one
process per test), so the sum measures the tests, not the machine's process
start or how many tests there are. A `mean_ms` budget holds the mean time
per run test instead of a total: a suite that only grew in tests passes, a
suite whose tests got slower fails, so its number is not raised each time
tests are added (it was raised six times as the suites grew). Skipped tests
are left out of the mean.
"""

import json
import os
import pathlib
import resource
import shutil
import statistics
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUDGETS = json.loads((ROOT / "scripts" / "test-budgets.json").read_text())


def rust(report):
    run = ET.parse(report).getroot()
    cpu_dir = report.parent / "cpu"
    cpu_file = cpu_dir / f"{run.get('uuid')}.tsv"
    wall_only = sys.platform == "win32"  # the wrapper is a bash script
    if wall_only:
        CLOCKS["rust"] = "wall time"
    # One line per try: a test retried (the `ci` profile) keeps its last.
    cpu = {}
    if cpu_file.exists():
        for line in cpu_file.read_text().splitlines():
            binary, test, ms = line.split("\t")
            cpu[(binary, test)] = float(ms)
    # Runs before this one are not needed again.
    for old in cpu_dir.glob("*.tsv"):
        if old != cpu_file:
            old.unlink()
    tests = []
    for case in run.iter("testcase"):
        key = (case.get("classname"), case.get("name"))
        name = "::".join(key)
        if key in cpu:
            tests.append((name, cpu[key]))
        elif case.find("skipped") is not None:
            continue
        elif not wall_only and case.find("failure") is None and case.find("error") is None:
            sys.exit(f"test-budget[rust]: {name} has no CPU time; is the wrapper in .config/nextest.toml loaded?")
        else:
            # A test killed for taking too long never got its CPU time written.
            tests.append((name, float(case.get("time", 0)) * 1000))
    return tests


def ui(report):
    tests = []
    for f in json.loads(report.read_text())["testResults"]:
        for t in f["assertionResults"]:
            name = f"{pathlib.Path(f['name']).name} > {t['fullName']}"
            cpu_ms = (t.get("meta") or {}).get("cpuMs")
            if t["status"] not in ("passed", "failed"):
                continue  # skipped or todo: never ran
            if cpu_ms is None:
                sys.exit(f"test-budget[ui]: {name} has no meta.cpuMs; is ui/src/test-setup.ts loaded?")
            tests.append((name, cpu_ms))
    return tests


def e2e(report):
    tests = []

    def walk(suite, prefix):
        title = f"{prefix} > {suite['title']}" if prefix else suite["title"]
        for spec in suite.get("specs", []):
            for test in spec["tests"]:
                if test.get("status") == "skipped":
                    continue
                ms = sum(r.get("duration", 0) for r in test["results"])
                tests.append((f"{title} > {spec['title']}", ms))
        for child in suite.get("suites", []):
            walk(child, title)

    for suite in json.loads(report.read_text())["suites"]:
        walk(suite, "")
    return tests


def start_ms(runs=50):
    """CPU time an empty process (`true`) costs here, median of `runs`."""
    true = shutil.which("true")
    if true is None or sys.platform == "win32":
        return 0.0
    costs = []
    for _ in range(runs):
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        subprocess.run([true], check=False)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        used = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
        costs.append(used * 1000)
    return statistics.median(costs)


PARSERS = {"rust": rust, "ui": ui, "ui-budget": ui, "e2e": e2e, "e2e-parallel": e2e, "e2e-webkit": e2e}
CLOCKS = {"rust": "CPU time", "ui": "CPU time", "ui-budget": "CPU time"}
START_MS = start_ms


def check(suite):
    budget = BUDGETS[suite]
    runs = []
    for name in budget.get("reports") or [budget["report"]]:
        # nextest's profile (NEXTEST_PROFILE, `ci` in CI) names its folder.
        report = ROOT / name.format(profile=os.environ.get("NEXTEST_PROFILE") or "default")
        if not report.exists():
            print(f"test-budget[{suite}]: report {name} missing", file=sys.stderr)
            return False
        runs.append(dict(PARSERS[suite](report)))
    # Each test's median over the runs: one run's noise (another process
    # warming the CPU's caches, a slower core) moves a median little.
    tests = [(name, statistics.median(run.get(name, 0) for run in runs)) for name in runs[0]]
    many = f", median of {len(runs)} runs" if len(runs) > 1 else ""
    if budget.get("less_start") and CLOCKS.get(suite) == "CPU time":
        start = START_MS()
        tests = [(name, max(ms - start, 0)) for name, ms in tests]
        many += f", less {start:.2f} ms process start each"
    total = sum(ms for _, ms in tests)
    clock = CLOCKS.get(suite, "wall time")
    # A run on parallel workers (e2e-parallel) is held to how long the run
    # took: the sum of its tests counts each worker's wait for the others
    # (owner, 2026-12-09: 112 tests summed 134 s in a 70 s run).
    if budget.get("whole_run"):
        report = ROOT / budget["report"]
        total = json.loads(report.read_text())["stats"]["duration"]
    ok = True
    whole = " for the whole run" if budget.get("whole_run") else ""
    mean = total / len(tests) if tests else 0.0
    if "mean_ms" in budget:
        print(
            f"test-budget[{suite}]: {len(tests)} tests, {total:.0f} ms {clock}{many}, "
            f"{mean:.1f} ms a test of {budget['mean_ms']} ms budget"
        )
    else:
        print(f"test-budget[{suite}]: {len(tests)} tests, {total:.0f} ms {clock}{whole}{many} of {budget['total_ms']} ms budget")
    print(f"  slowest ({clock}):")
    for name, ms in sorted(tests, key=lambda t: -t[1])[:5]:
        print(f"  {ms:8.0f} ms  {name}")
    # A warn-only budget (ui, e2e-parallel) says so and fails nothing: one
    # run's sum depends on the machine; `strict` names the recipe that checks.
    level = "warning" if budget.get("warn_only") else "error"
    if "mean_ms" in budget:
        if mean > budget["mean_ms"]:
            print(f"{level}: {suite} tests took {mean:.1f} ms {clock} a test, budget {budget['mean_ms']} ms", file=sys.stderr)
            ok = False
    elif total > budget["total_ms"]:
        print(f"{level}: {suite} suite took {total:.0f} ms {clock}{whole}, budget {budget['total_ms']} ms", file=sys.stderr)
        ok = False
    for name, ms in tests:
        if ms > budget["per_test_ms"]:
            print(f"{level}: {name} took {ms:.0f} ms {clock}, per-test budget {budget['per_test_ms']} ms", file=sys.stderr)
            ok = False
    if not ok and budget.get("warn_only"):
        if "strict" in budget:
            print(f"{level}: run `just {budget['strict']}` to check the budget", file=sys.stderr)
        return True
    return ok


if __name__ == "__main__":
    suites = sys.argv[1:] or list(PARSERS)
    results = [check(s) for s in suites]
    sys.exit(0 if all(results) else 1)
