import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_commit_lines as lines  # noqa: E402

BODY = "fix(ui): keep the row open\n\nWhy.\n\nPerformance: none, one flag.\nRisk: low; revert to back out.\n"


class CommitLines(unittest.TestCase):
    def test_a_change_with_both_lines_passes(self):
        self.assertEqual(lines.problems(BODY), [])

    def test_a_change_without_them_names_each(self):
        self.assertEqual(
            lines.problems("feat(core)!: new step\n\nBody.\n"),
            [
                "commit message: add a `Performance: ...` line to the body (CLAUDE.md, Rules)",
                "commit message: add a `Risk: ...` line to the body (CLAUDE.md, Rules)",
            ],
        )

    def test_an_empty_line_does_not_count(self):
        self.assertEqual(
            lines.problems(BODY.replace("Risk: low; revert to back out.", "Risk:")),
            ["commit message: add a `Risk: ...` line to the body (CLAUDE.md, Rules)"],
        )

    def test_other_kinds_and_git_made_commits_pass(self):
        for subject in ("docs: words", "test(ui): case", "chore: bump", "Revert \"fix: x\"", "fixup! fix: x"):
            self.assertEqual(lines.problems(subject + "\n"), [], subject)

    def test_git_comment_lines_are_not_the_message(self):
        self.assertEqual(len(lines.problems("fix: x\n# Performance: none\n# Risk: low\n")), 2)


if __name__ == "__main__":
    unittest.main()
