"""Tests for check_markup_escapes.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_markup_escapes  # noqa: E402


class Escapes(unittest.TestCase):
    def test_an_escape_in_a_quoted_attribute_or_text_is_named_by_line(self):
        text = '<p>one</p>\n<button title="Open {name}\\n{path}">x</button>\n<p>a\\tb</p>\n'
        self.assertEqual(check_markup_escapes.escapes(text), [2, 3])

    def test_escapes_in_expressions_code_styles_and_comments_are_fine(self):
        text = (
            '<script lang="ts">\nconst a = "x\\ny";\n</script>\n'
            "<!-- a \\n in a comment -->\n"
            '<button title="Open {name}{`\\n${path}`}" data-x={"\\t"}>{"\\n"}</button>\n'
            '<style>\n.a::before { content: "\\2014"; }\n</style>\n'
        )
        self.assertEqual(check_markup_escapes.escapes(text), [])

    def test_nested_braces_stay_code(self):
        text = '<p title="{f({ a: "\\n" })} and\\u00a0more">x</p>\n'
        self.assertEqual(check_markup_escapes.escapes(text), [1])


if __name__ == "__main__":
    unittest.main()
