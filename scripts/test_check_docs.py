"""Tests for check_docs.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_docs as docs  # noqa: E402

OLD = """# 0001. Old decision

- Status: accepted
- Date: 2026-11-24

## Decision

Text.
"""

NEW = """# 0002. New decision

- Status: accepted
- Amends: ADR 0001 (the old part), and `old-spec.md`

## Decision

Text, see ADR 0002.
"""

SPEC = """# Old spec

Status: built.

## What
"""


class Docs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = pathlib.Path(self.dir.name)
        for folder in ("docs/adr", "docs/specs", "crates/core"):
            (self.root / folder).mkdir(parents=True)
        (self.root / "crates/core/Cargo.toml").write_text("")
        self.write("docs/adr/0001-old.md", OLD)
        self.write("docs/adr/0002-new.md", NEW)
        self.write("docs/specs/old-spec.md", SPEC)
        self.write(
            "docs/adr/README.md",
            "- [0001](0001-old.md) Old (amended by 0002)\n- [0002](0002-new.md) New\n",
        )
        self.write("docs/architecture.md", "| `crates/core` | The core |\n")

    def write(self, rel, text):
        (self.root / rel).write_text(text)

    def mark(self):
        self.write("docs/adr/0001-old.md", OLD.replace("- Date:", "- Amended by: ADR 0002 (new)\n- Date:"))
        self.write("docs/specs/old-spec.md", SPEC.replace("\n\nStatus", "\n\n> Amended by ADR 0002.\n\nStatus"))

    def test_an_amendment_without_a_mark_back_fails(self):
        errors = docs.check(self.root)
        self.assertIn(
            "docs/adr/0001-old.md: no 'Amended by: ADR 0002' in its header (docs/adr/0002-new.md amends it)",
            errors,
        )
        self.assertTrue(any(e.startswith("docs/specs/old-spec.md: no 'Amended by ADR 0002'") for e in errors))

    def test_marks_in_the_headers_pass(self):
        self.mark()
        self.assertEqual(docs.check(self.root), [])

    def test_a_mark_below_the_header_does_not_count(self):
        self.mark()
        self.write("docs/adr/0001-old.md", OLD + "\n## Notes\n\nAmended by ADR 0002.\n")
        self.assertEqual(len(docs.check(self.root)), 1)

    def test_an_amends_section_and_a_wrapped_mark_count(self):
        self.mark()
        self.write("docs/adr/0002-new.md", "# 0002. New\n\n- Status: accepted\n\n## Amends\n\n- **ADR 0001.** Less.\n")
        self.write("docs/adr/0001-old.md", OLD.replace("- Date:", "- Amended by: an old note and ADR\n  0002 (new)\n- Date:"))
        self.assertEqual(docs.check(self.root), [])

    def test_a_missing_adr_number_fails(self):
        self.mark()
        self.write("docs/specs/other.md", "# Other\n\nSee ADR 0007 and 0009.\n")
        self.assertEqual(
            docs.check(self.root),
            ["docs/specs/other.md:3: ADR 0007 does not exist", "docs/specs/other.md:3: ADR 0009 does not exist"],
        )

    def test_dates_are_not_adr_numbers(self):
        self.mark()
        self.write("docs/adr/0002-new.md", NEW.replace("(the old part)", "(2026-12-10, the old part)"))
        self.assertEqual(docs.check(self.root), [])

    def test_the_index_links_every_adr_and_names_amenders(self):
        self.mark()
        self.write("docs/adr/README.md", "- [0001](0001-old.md) Old\n")
        self.assertEqual(
            docs.check(self.root),
            [
                "docs/adr/README.md: the line for 0001 does not name its amender(s) 0002",
                "docs/adr/README.md: does not link 0002-new.md",
            ],
        )

    def test_paths_and_the_crate_map(self):
        self.mark()
        (self.root / "crates/gone").mkdir()
        (self.root / "crates/gone/Cargo.toml").write_text("")
        self.write("CLAUDE.md", "Read `docs/missing.md`, `crates/*/src`, `ui/dist` and `docs/adr/0001-old.md`.\n")
        self.assertEqual(
            docs.check(self.root),
            [
                "CLAUDE.md:1: `docs/missing.md` does not exist",
                "docs/architecture.md: the crate map does not name `crates/gone`",
            ],
        )

    def test_agent_pages_are_checked_and_named_in_claude_md(self):
        self.mark()
        (self.root / "docs/agents").mkdir()
        self.write("CLAUDE.md", "Before tests read `docs/agents/tests.md`.\n")
        self.write("docs/agents/tests.md", "See `docs/gone.md`.\n")
        self.write("docs/agents/orphan.md", "Nothing points here.\n")
        self.assertEqual(
            docs.check(self.root),
            [
                "docs/agents/tests.md:1: `docs/gone.md` does not exist",
                "CLAUDE.md does not name `docs/agents/orphan.md`",
            ],
        )

    def test_journeys_are_the_tagged_tests_and_the_listed_ones(self):
        self.mark()
        (self.root / "tests/e2e/specs").mkdir(parents=True)
        self.write(
            "tests/e2e/specs/a.spec.ts",
            'test("opens a folder", { tag: "@journey" }, async () => {});\n'
            'test(\n  "keeps a task",\n  {\n    tag: "@journey",\n  },\n  async () => {},\n);\n'
            'test("not a journey", { tag: "@extra" }, async () => {});\n',
        )
        self.write(
            "docs/testing.md",
            '# Testing\n\n## Journeys\n\n- `tests/e2e/specs/a.spec.ts`: "opens a folder"\n'
            '- `tests/e2e/specs/a.spec.ts`: "was renamed"\n\n## Next\n',
        )
        self.assertEqual(
            docs.check(self.root),
            [
                'tests/e2e/specs/a.spec.ts: the journey "keeps a task" is not listed under ## Journeys in docs/testing.md',
                'docs/testing.md: the journey "was renamed" is not a test tagged @journey in tests/e2e/specs/a.spec.ts',
            ],
        )

    def test_the_repository_passes(self):
        self.assertEqual(docs.check(docs.ROOT), [])


if __name__ == "__main__":
    unittest.main()
