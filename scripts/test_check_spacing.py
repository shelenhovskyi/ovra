"""Tests for check_spacing.py: python3 -B -m unittest discover -s scripts"""

import contextlib
import io
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_spacing as spacing  # noqa: E402


class Spacing(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = pathlib.Path(self.dir.name)
        (self.root / "ui/src/a").mkdir(parents=True)
        self.baseline = self.root / "baseline.json"

    def write(self, name, text):
        (self.root / "ui/src" / name).write_text(text)

    def check(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            ok = spacing.check(self.root, self.baseline)
        return ok, out.getvalue() + err.getvalue()

    def test_counts_px_spacing_but_not_hairlines_or_tokens(self):
        css = """
          .a { padding: 6px var(--sp-2); margin: 0 1px; gap: 2px; }
          .b { inset: -10px 0 auto; width: 300px; padding-inline: calc(var(--sp-2) + 4px); }
          /* padding: 12px in a comment */
        """
        self.assertEqual(spacing.stray(css), ["padding: 6px var(--sp-2)", "inset: -10px 0 auto",
                                              "padding-inline: calc(var(--sp-2) + 4px)"])

    def test_reads_only_svelte_style_blocks(self):
        self.write("a/A.svelte", '<div style="padding: 6px">6px</div>\n<style>\n  .x { gap: 6px; }\n</style>\n')
        self.assertEqual(spacing.counts(self.root), {"ui/src/a/A.svelte": 1})

    def test_a_file_may_not_gain_px_values(self):
        self.write("a/a.css", ".x { gap: 6px; padding: 10px; }")
        self.baseline.write_text(json.dumps({"ui/src/a/a.css": 1}))
        ok, out = self.check()
        self.assertFalse(ok)
        self.assertIn("padding: 10px", out)

    def test_update_only_lowers_the_baseline(self):
        self.write("a/a.css", ".x { gap: 6px; padding: 10px; }")
        self.write("a/b.css", ".x { gap: 6px; }")
        self.baseline.write_text(json.dumps({"ui/src/a/a.css": 1, "ui/src/a/b.css": 3}))
        spacing.update(self.root, self.baseline)
        self.assertEqual(json.loads(self.baseline.read_text()), {"ui/src/a/a.css": 1, "ui/src/a/b.css": 1})
        ok, _ = self.check()
        self.assertFalse(ok)


if __name__ == "__main__":
    unittest.main()
