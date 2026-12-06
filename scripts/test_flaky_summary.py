import os
import tempfile
import unittest

from flaky_summary import flaky

JUNIT = """<testsuites>
<testsuite name="ovra-pty">
  <testcase name="steady"/>
  <testcase name="wobbly"><flakyFailure message="x"/></testcase>
  <testcase name="broken"><flakyFailure message="x"/><failure message="y"/></testcase>
</testsuite>
</testsuites>"""


class FlakyTest(unittest.TestCase):
    def test_lists_only_tests_that_passed_on_a_retry(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "junit.xml")
            with open(path, "w") as f:
                f.write(JUNIT)
            self.assertEqual(flaky(path), ["ovra-pty wobbly"])

    def test_a_missing_file_lists_nothing(self):
        self.assertEqual(flaky("/nonexistent/junit.xml"), [])


if __name__ == "__main__":
    unittest.main()
