"""Tests for check_test_budgets.py: python3 -B -m unittest discover -s scripts"""

import contextlib
import io
import json
import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_test_budgets as budgets  # noqa: E402


def vitest_report(dir, *tests):
    report = pathlib.Path(dir) / "vitest.json"
    results = [{"fullName": name, "status": "passed", "duration": wall, "meta": meta} for name, wall, meta in tests]
    report.write_text(json.dumps({"testResults": [{"name": "/ui/src/a.test.ts", "assertionResults": results}]}))
    return report


class UiSuite(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.addCleanup(setattr, budgets, "ROOT", budgets.ROOT)
        self.addCleanup(setattr, budgets, "BUDGETS", budgets.BUDGETS)
        budgets.ROOT = pathlib.Path(self.dir.name)
        budgets.BUDGETS = {"ui": {"report": "vitest.json", "total_ms": 100, "per_test_ms": 50}}

    def check(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            ok = budgets.check("ui")
        return ok, out.getvalue(), err.getvalue()

    def test_counts_cpu_time_not_wall_time(self):
        vitest_report(self.dir.name, ("slow wall", 900, {"cpuMs": 40}), ("fast", 5, {"cpuMs": 30}))
        ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("2 tests, 70 ms CPU time of 100 ms budget", out)
        self.assertIn("slowest (CPU time)", out)

    def test_fails_a_test_over_its_cpu_budget(self):
        vitest_report(self.dir.name, ("busy", 10, {"cpuMs": 60}))
        ok, _, err = self.check()
        self.assertFalse(ok)
        self.assertIn("busy took 60 ms CPU time, per-test budget 50 ms", err)

    def test_a_mean_budget_passes_more_tests_and_fails_slower_ones(self):
        budgets.BUDGETS = {"ui": {"report": "vitest.json", "mean_ms": 20, "per_test_ms": 50}}
        vitest_report(self.dir.name, *[(f"t{i}", 1, {"cpuMs": 15}) for i in range(40)])
        ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("40 tests, 600 ms CPU time, 15.0 ms a test of 20 ms budget", out)
        vitest_report(self.dir.name, ("a", 1, {"cpuMs": 25}), ("b", 1, {"cpuMs": 20}))
        ok, _, err = self.check()
        self.assertFalse(ok)
        self.assertIn("ui tests took 22.5 ms CPU time a test, budget 20 ms", err)

    def test_skipped_tests_stay_out_of_the_mean(self):
        budgets.BUDGETS = {"ui": {"report": "vitest.json", "mean_ms": 20, "per_test_ms": 50}}
        report = vitest_report(self.dir.name, ("ran", 1, {"cpuMs": 18}))
        data = json.loads(report.read_text())
        data["testResults"][0]["assertionResults"].append({"fullName": "later", "status": "skipped", "meta": {}})
        report.write_text(json.dumps(data))
        ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("1 tests, 18 ms CPU time, 18.0 ms a test", out)

    def test_stops_when_a_run_test_has_no_cpu_time(self):
        vitest_report(self.dir.name, ("unmeasured", 10, {}))
        with self.assertRaises(SystemExit) as stop:
            self.check()
        self.assertIn("unmeasured has no meta.cpuMs", str(stop.exception.code))


class UiBudget(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.addCleanup(setattr, budgets, "ROOT", budgets.ROOT)
        self.addCleanup(setattr, budgets, "BUDGETS", budgets.BUDGETS)
        budgets.ROOT = pathlib.Path(self.dir.name)
        budgets.BUDGETS = {
            "ui": {"report": "1/vitest.json", "total_ms": 100, "per_test_ms": 80, "warn_only": True, "strict": "ui-budget"},
            "ui-budget": {"reports": ["1/vitest.json", "2/vitest.json", "3/vitest.json"], "total_ms": 100, "per_test_ms": 80},
        }

    def runs(self, *cpu):
        for n, (a, b) in enumerate(cpu, 1):
            (pathlib.Path(self.dir.name) / str(n)).mkdir()
            vitest_report(pathlib.Path(self.dir.name) / str(n), ("a", 1, {"cpuMs": a}), ("b", 1, {"cpuMs": b}))

    def check(self, suite):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            ok = budgets.check(suite)
        return ok, out.getvalue(), err.getvalue()

    def test_one_slow_run_only_warns(self):
        self.runs((70, 60))
        ok, _, err = self.check("ui")
        self.assertTrue(ok)
        self.assertIn("warning: ui suite took 130 ms", err)
        self.assertIn("run `just ui-budget`", err)

    def test_the_budget_takes_each_tests_median_of_the_runs(self):
        self.runs((70, 60), (40, 30), (45, 35))
        ok, out, err = self.check("ui-budget")
        self.assertTrue(ok, err)
        self.assertIn("2 tests, 80 ms CPU time, median of 3 runs of 100 ms budget", out)

    def test_the_budget_fails_when_the_median_is_over(self):
        self.runs((70, 60), (60, 50), (20, 10))
        ok, _, err = self.check("ui-budget")
        self.assertFalse(ok)
        self.assertIn("error: ui-budget suite took 110 ms", err)


def nextest_report(dir, cpu, *cases):
    """cases: (binary, test, wall_s, child_xml); cpu: lines of the wrapper's file."""
    report = pathlib.Path(dir) / "junit.xml"
    xml = "".join(f'<testcase classname="{b}" name="{t}" time="{w}">{c}</testcase>' for b, t, w, c in cases)
    report.write_text(f'<testsuites uuid="run1"><testsuite name="x">{xml}</testsuite></testsuites>')
    (pathlib.Path(dir) / "cpu").mkdir()
    (pathlib.Path(dir) / "cpu" / "run1.tsv").write_text("".join(f"{b}\t{t}\t{ms}\n" for b, t, ms in cpu))
    return report


class RustSuite(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.addCleanup(setattr, budgets, "ROOT", budgets.ROOT)
        self.addCleanup(setattr, budgets, "BUDGETS", budgets.BUDGETS)
        budgets.ROOT = pathlib.Path(self.dir.name)
        budgets.BUDGETS = {"rust": {"report": "junit.xml", "total_ms": 100, "per_test_ms": 50}}

    def check(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            ok = budgets.check("rust")
        return ok, out.getvalue(), err.getvalue()

    def test_counts_cpu_time_not_wall_time(self):
        nextest_report(
            self.dir.name,
            [("core", "slow_wall", 40), ("core", "fast", 30)],
            ("core", "slow_wall", 0.9, ""),
            ("core", "fast", 0.005, ""),
        )
        ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("2 tests, 70 ms CPU time of 100 ms budget", out)

    def test_fails_a_test_over_its_cpu_budget(self):
        nextest_report(self.dir.name, [("core", "busy", 60)], ("core", "busy", 0.01, ""))
        ok, _, err = self.check()
        self.assertFalse(ok)
        self.assertIn("core::busy took 60 ms CPU time, per-test budget 50 ms", err)

    def test_a_killed_test_counts_its_wall_time(self):
        nextest_report(self.dir.name, [], ("core", "hangs", 3.0, "<failure/>"))
        ok, _, err = self.check()
        self.assertFalse(ok)
        self.assertIn("core::hangs took 3000 ms", err)

    def test_stops_when_a_passed_test_has_no_cpu_time(self):
        nextest_report(self.dir.name, [], ("core", "unmeasured", 0.01, ""))
        with self.assertRaises(SystemExit) as stop:
            self.check()
        self.assertIn("core::unmeasured has no CPU time", str(stop.exception.code))

    def test_drops_the_files_of_earlier_runs(self):
        nextest_report(self.dir.name, [("core", "t", 1)], ("core", "t", 0.01, ""))
        old = pathlib.Path(self.dir.name) / "cpu" / "run0.tsv"
        old.write_text("")
        self.check()
        self.assertFalse(old.exists())
        self.assertTrue((pathlib.Path(self.dir.name) / "cpu" / "run1.tsv").exists())

    def test_a_retried_test_counts_its_last_try(self):
        nextest_report(
            self.dir.name,
            [("core", "flaky", 60), ("core", "flaky", 20)],
            ("core", "flaky", 0.02, "<flakyFailure/>"),
        )
        ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("1 tests, 20 ms CPU time", out)

    def test_less_start_takes_the_process_start_off_each_test(self):
        budgets.BUDGETS = {"rust": {"report": "junit.xml", "total_ms": 100, "per_test_ms": 50, "less_start": True}}
        nextest_report(
            self.dir.name,
            [("core", "busy", 52), ("core", "empty", 1)],
            ("core", "busy", 0.01, ""),
            ("core", "empty", 0.01, ""),
        )
        with mock.patch.object(budgets, "START_MS", lambda: 2.0):
            ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("2 tests, 50 ms CPU time, less 2.00 ms process start each of 100 ms budget", out)

    def test_start_ms_measures_an_empty_process(self):
        start = budgets.start_ms(runs=5)
        self.assertGreaterEqual(start, 0)
        self.assertLess(start, 50)

    def test_reads_the_report_of_nextests_profile(self):
        budgets.BUDGETS = {"rust": {"report": "{profile}/junit.xml", "total_ms": 100, "per_test_ms": 50}}
        ci = pathlib.Path(self.dir.name) / "ci"
        ci.mkdir()
        nextest_report(ci, [("core", "t", 5)], ("core", "t", 0.01, ""))
        with mock.patch.dict(os.environ, {"NEXTEST_PROFILE": "ci"}):
            ok, out, err = self.check()
        self.assertTrue(ok, err)
        self.assertIn("1 tests, 5 ms", out)


if __name__ == "__main__":
    unittest.main()
