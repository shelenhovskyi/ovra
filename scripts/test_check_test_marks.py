"""Tests for check_test_marks.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_test_marks  # noqa: E402


class Marks(unittest.TestCase):
    def test_focused_fixme_and_unconditional_skips_are_named(self):
        text = (
            'it.only("one", () => {});\n'
            '  test.describe.only("all", () => {});\n'
            "test.fixme('later', async () => {});\n"
            "describe.skip(`group`, () => {});\n"
            "  test.skip();\n"
        )
        lines = [line for line, _ in check_test_marks.marks(text, rust=False)]
        self.assertEqual(lines, [1, 2, 3, 4, 5])

    def test_a_conditional_skip_and_look_alikes_are_fine(self):
        text = (
            'test.skip(noSandbox, "needs bubblewrap (bwrap) on PATH");\n'
            "boards.skip(\"t1\", \"b1\");\n"
            "store.getAll(IDBKeyRange.only([project, path]));\n"
            "'  it.only(\"in a fixture string\", () => {});',\n"
        )
        self.assertEqual(check_test_marks.marks(text, rust=False), [])

    def test_ignore_must_say_where_the_test_runs(self):
        text = (
            "#[ignore]\n"
            '#[ignore = "slow"]\n'
            '#[ignore = "runs the real Chromium: just browser-live"]\n'
            '    #[ignore = "a real Windows token; the Windows CI job runs it"]\n'
            '    "#[ignore]",\n'
            '#[ignore = "a helper process of a_secret_never_leaks"]\n'
            '#[ignore = "the internet: run on a Mac with --ignored"]\n'
        )
        lines = [line for line, _ in check_test_marks.marks(text, rust=True)]
        self.assertEqual(lines, [1, 2])


if __name__ == "__main__":
    unittest.main()
