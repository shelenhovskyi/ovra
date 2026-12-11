"""Tests for check_hover_steady.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_hover_steady as steady  # noqa: E402


class HoverSteady(unittest.TestCase):
    def test_a_button_put_back_in_the_flow_under_the_pointer_is_found(self):
        # The answer bubble of the owner's build, 2026-12-11.
        css = """
          .said:not(:hover, :focus-within) .change { position: absolute; top: 0; left: 0; opacity: 0; }
          .row:hover .grip { display: inline-flex; }
          .tab:hover { font-weight: 600; }
          @media (hover: hover) { .card:hover { padding: 4px; } }
        """
        self.assertEqual(
            steady.moving(css),
            [
                ".said:not(:hover, :focus-within) .change { position, top, left }",
                ".row:hover .grip { display }",
                ".tab:hover { font-weight }",
                ".card:hover { padding }",
            ],
        )

    def test_fills_kept_room_rest_states_and_marked_rules_pass(self):
        css = """
          .row:hover { background: var(--hover); color: var(--text); cursor: pointer; }
          .row:not(:hover) .grip { visibility: hidden; opacity: 0; }
          .btn:hover { transform: translateY(-1px); outline: 2px solid; box-shadow: none; }
          .primary:not(:disabled), .primary:hover:not(:disabled) { font-weight: 500; }
          /* steady on hover: the dot and the cross swap in one fixed square. */
          .tab:hover .dot { display: none; }
          .plain { display: grid; }
        """
        self.assertEqual(steady.moving(css), [])

    def test_the_ui_has_none(self):
        self.assertEqual(steady.findings(), [])


if __name__ == "__main__":
    unittest.main()
