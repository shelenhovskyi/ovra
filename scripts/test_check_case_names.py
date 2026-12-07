"""Tests for check_case_names.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_case_names  # noqa: E402


class Clashes(unittest.TestCase):
    def test_files_that_differ_only_in_case_clash(self):
        found = check_case_names.clashes(["ui/src/side/Data.test.ts", "ui/src/side/data.test.ts", "ui/a.ts"])
        self.assertEqual(found, [["ui/src/side/Data.test.ts", "ui/src/side/data.test.ts"]])

    def test_folders_that_differ_only_in_case_clash(self):
        found = check_case_names.clashes(["src/Side/a.ts", "src/side/b.ts"])
        self.assertEqual(found, [["src/Side", "src/side"]])

    def test_distinct_names_pass(self):
        self.assertEqual(check_case_names.clashes(["Data.svelte", "data.ts", "README.md"]), [])


if __name__ == "__main__":
    unittest.main()
