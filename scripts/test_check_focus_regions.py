"""Tests for check_focus_regions.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_focus_regions as regions  # noqa: E402


class FocusRegions(unittest.TestCase):
    def test_a_scroll_area_tab_stop_needs_data_region(self):
        # The conversation of the owner's build, 2026-12-11.
        markup = """
          <div class="transcript" role="log" tabindex="0" bind:this={box}></div>
          <pre class="code" tabindex={whole ? 0 : -1}>{text}</pre>
          <div class="lines" role="log" tabindex="0" data-region></div>
          <div role="listbox" tabindex="0"></div>
          <li tabindex={0} onkeydown={(e) => menu(e)}></li>
          <span role="button" tabindex="0"></span>
          <button tabindex="0"></button>
        """
        missing, _, _ = regions.places(markup)
        self.assertEqual(len(missing), 2)
        self.assertIn("<div> tabindex='0'", missing[0])
        self.assertIn("<pre>", missing[1])

    def test_a_ring_of_its_own_on_a_focus_place_is_found(self):
        markup = """
          <h2 class="title" tabindex="-1">Task</h2>
          <div class="box" role="group" tabindex="-1" onkeydown={keys}></div>
          <div class="item" role="option" tabindex="-1"></div>
          <div class="log" tabindex="0" data-region></div>
        """
        _, classes, tags = regions.places(markup)
        css = """
          .title:focus:not(:focus-visible) { outline: 0; }
          .box:focus { box-shadow: inset 0 0 0 2px var(--accent); }
          [tabindex="-1"]:focus-visible { outline: 2px solid; }
          .log:focus-visible { outline-offset: -2px; }
          h2:focus-visible { outline: 2px solid; }
          .item:focus-visible { outline: 2px solid; }
          .box:focus-within { outline: 1px solid; }
          .title:focus { color: red; }
          button:focus-visible { outline: none; }
        """
        self.assertEqual(
            regions.rings(css, classes, tags),
            [
                ".title:focus:not(:focus-visible)",
                ".box:focus",
                '[tabindex="-1"]:focus-visible',
                ".log:focus-visible",
                "h2:focus-visible",
            ],
        )

    def test_the_ui_has_none(self):
        self.assertEqual(regions.findings(), [])


if __name__ == "__main__":
    unittest.main()
