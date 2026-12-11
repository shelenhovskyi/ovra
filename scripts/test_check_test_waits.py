"""Tests for check_test_waits.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_test_waits  # noqa: E402


class Yields(unittest.TestCase):
    def test_a_counted_an_open_ended_and_a_single_yield_are_named_by_line(self):
        text = (
            "async fn t() {\n"
            "    for _ in 0..100 {\n"
            "        tokio::task::yield_now().await;\n"
            "    }\n"
            "    while !done() {\n"
            "        std::thread::yield_now();\n"
            "    }\n"
            "    tokio::task::yield_now ().await;\n"
            "}\n"
            "use tokio::task::yield_now as turn;\n"
            'let url = "http://x"; std::thread::yield_now();\n'
        )
        self.assertEqual(check_test_waits.yields(text), [3, 6, 8, 10, 11])

    def test_comments_and_other_names_are_fine(self):
        text = (
            "// waits without yield_now() turns\n"
            "let x = 1; // not yield_now()\n"
            "fn yield_nowhere() {}\n"
            'let text = "yield_now() in a string";\n'
            "wait::until(\"the push\", || pushed()).await;\n"
        )
        self.assertEqual(check_test_waits.yields(text), [])


if __name__ == "__main__":
    unittest.main()
