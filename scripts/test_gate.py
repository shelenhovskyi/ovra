import json
import pathlib
import tempfile
import threading
import unittest
from unittest import mock

import gate

ROOT = pathlib.Path(__file__).resolve().parent.parent
AREAS = json.loads((ROOT / "tests" / "e2e" / "areas.json").read_text())
DIRS = {"ovra-core": "crates/core", "ovra-pty": "crates/pty", "ovra-daemon": "crates/daemon", "ovra-app": "app"}
USERS = {
    "ovra-core": {"ovra-pty", "ovra-daemon", "ovra-app"},
    "ovra-pty": {"ovra-daemon", "ovra-app"},
    "ovra-daemon": set(),
    "ovra-app": set(),
}


def plan(files, look=False):
    return gate.plan(files, DIRS, USERS, AREAS, look)


class Plan(unittest.TestCase):
    def test_a_crate_runs_its_own_tests_and_clippy_on_itself_and_its_dependents(self):
        p = plan(["crates/pty/src/lib.rs"])
        self.assertEqual(p["nextest"], {"ovra-pty"})
        self.assertEqual(p["clippy"], {"ovra-pty", "ovra-daemon"})
        self.assertTrue(p["clippy_app"])
        self.assertEqual(p["e2e"], {"terminal", "terminal-sessions", "commands"})
        self.assertIsNone(p["vitest"])
        self.assertFalse(p["deny"])

    def test_changed_crates_and_their_dependents_are_checked_for_windows(self):
        p = plan(["crates/pty/src/lib.rs"])
        self.assertEqual(p["windows"], {"ovra-pty", "ovra-daemon"})
        self.assertEqual(plan(["docs/testing.md"])["windows"], set())

    def test_the_windows_check_builds_tests_with_warnings_as_errors(self):
        p = plan(["crates/pty/src/lib.rs"])
        with mock.patch.object(gate, "windows_ready", return_value=True):
            cmd = next(c for c in gate.steps(p, "base") if "check" in c)
        self.assertEqual(cmd[:2], ["env", "RUSTFLAGS=-D warnings"])
        self.assertIn("x86_64-pc-windows-gnu", cmd)
        self.assertIn("--tests", cmd)
        with mock.patch.object(gate, "windows_ready", return_value=False):
            self.assertFalse(any("check" in c for c in gate.steps(p, "base")))

    def test_the_core_runs_its_own_flows_not_every_crate_s(self):
        p = plan(["crates/core/src/orchestration/mod.rs"])
        self.assertEqual(p["nextest"], {"ovra-core"})
        self.assertEqual(p["clippy"], set(DIRS) - {"ovra-app"})
        self.assertEqual(p["e2e"], set(AREAS["crates"]["ovra-core"]))

    def test_a_ui_area_runs_related_unit_tests_and_its_specs_without_look_ones(self):
        p = plan(["ui/src/terminal/Terminal.svelte"])
        self.assertEqual(p["vitest"], "changed")
        self.assertTrue(p["svelte_check"])
        self.assertEqual(p["nextest"], set())
        self.assertIn("terminal", p["e2e"])
        self.assertFalse(p["e2e_look"])

    def test_a_ui_unit_test_alone_runs_no_e2e(self):
        p = plan(["ui/src/terminal/Terminal.test.ts"])
        self.assertEqual(p["e2e"], set())
        self.assertEqual(p["vitest"], "changed")

    def test_shared_kit_runs_every_spec(self):
        self.assertIn("*", plan(["ui/src/kit/Button.svelte"], look=True)["e2e"])

    def test_a_changed_spec_runs_itself_with_look_tests(self):
        p = plan(["tests/e2e/specs/layout.spec.ts"])
        self.assertEqual(p["e2e"], {"layout"})
        self.assertTrue(p["e2e_look"])

    def test_manifests_wake_the_tools_that_read_them(self):
        p = plan(["crates/pty/Cargo.toml"])
        self.assertTrue(p["deny"] and p["machete"])
        self.assertTrue(plan(["ui/package.json"])["knip"])
        self.assertEqual(plan(["ui/package.json"])["vitest"], "all")

    def test_docs_run_only_the_repo_rules(self):
        p = plan(["docs/testing.md"])
        self.assertFalse(any(p[k] for k in ("fmt", "clippy", "nextest", "biome", "vitest", "e2e", "knip")))


class Look(unittest.TestCase):
    def test_css_kit_and_style_lines_count_as_look(self):
        self.assertTrue(gate.look_changed(["ui/src/shell/theme.css"], lambda f: ""))
        self.assertTrue(gate.look_changed(["ui/src/a/B.svelte"], lambda f: '+  <div class="row">'))
        diff = " <script>\n let a = 1;\n </script>\n <style>\n-  .a { gap: 4px; }\n+  .a { gap: 8px; }\n </style>\n"
        self.assertTrue(gate.look_changed(["ui/src/a/B.svelte"], lambda f: diff))

    def test_logic_only_is_not_look(self):
        diff = " <script>\n-  let a = 1;\n+  let a = 2;\n </script>\n <style>\n  .a { gap: 4px; }\n </style>\n"
        self.assertFalse(gate.look_changed(["ui/src/a/B.svelte"], lambda f: diff))
        self.assertFalse(gate.look_changed(["ui/src/a/b.ts"], lambda f: "+x"))


class Areas(unittest.TestCase):
    def test_every_named_spec_exists(self):
        specs = {p.name.removesuffix(".spec.ts") for p in (ROOT / "tests" / "e2e" / "specs").glob("*.spec.ts")}
        named = {s for v in AREAS["paths"].values() for s in v} | set(AREAS["unmapped_ui"])
        named |= {s for v in AREAS["crates"].values() for s in v}
        self.assertEqual(named - specs - {"*"}, set())

    def test_every_ui_area_folder_is_mapped(self):
        folders = {f"ui/src/{p.name}/" for p in (ROOT / "ui" / "src").iterdir() if p.is_dir()}
        self.assertEqual(folders - set(AREAS["paths"]), set())


if __name__ == "__main__":
    unittest.main()


class OneAtATime(unittest.TestCase):
    def test_a_second_gate_says_it_waits_and_runs_after_the_first(self):
        lock = pathlib.Path(tempfile.mkdtemp()) / "gate.lock"
        held, release, order = threading.Event(), threading.Event(), []

        def first():
            with gate.one_at_a_time(lock, lambda: order.append("first waited")):
                held.set()
                release.wait(2)
                order.append("first ends")

        thread = threading.Thread(target=first)
        thread.start()
        held.wait(2)
        with gate.one_at_a_time(lock, lambda: (order.append("second waits"), release.set())):
            order.append("second runs")
        thread.join(2)
        self.assertEqual(order, ["second waits", "first ends", "second runs"])

    def test_a_free_lock_does_not_wait(self):
        lock = pathlib.Path(tempfile.mkdtemp()) / "gate.lock"
        waited = []
        with gate.one_at_a_time(lock, lambda: waited.append(True)):
            pass
        self.assertEqual(waited, [])
