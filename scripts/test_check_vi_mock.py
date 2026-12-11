"""Tests for check_vi_mock.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_vi_mock  # noqa: E402


class ViMockTest(unittest.TestCase):
    def test_reads_the_isolated_list_without_comments(self):
        config = 'const ISOLATED = [\n  // "src/old.test.ts",\n  "src/a.test.ts",\n  "src/b.test.ts", // why\n];\n'
        self.assertEqual(check_vi_mock.isolated(config), {"src/a.test.ts", "src/b.test.ts"})

    def test_finds_mock_calls_but_not_comments(self):
        self.assertTrue(check_vi_mock.mocks('vi.mock("./pdf", () => import("./pdf-fake"));'))
        self.assertTrue(check_vi_mock.mocks('  vi.doMock("./x");'))
        self.assertFalse(check_vi_mock.mocks('// vi.mock("./pdf")\nvi.fn();'))


if __name__ == "__main__":
    unittest.main()
