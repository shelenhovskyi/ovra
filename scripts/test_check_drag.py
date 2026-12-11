"""Tests for check_drag.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_drag  # noqa: E402


class Drag(unittest.TestCase):
    def test_page_drags_are_found(self):
        # The project head and the editor tab of the owner's build, 2026-12-11.
        markup = """
          <button draggable={ondrag ? "true" : undefined} ondragstart={start}>
          <button role="tab" draggable="true">
          <div draggable=true>
        """
        self.assertEqual(
            check_drag.offending(markup),
            ['draggable={ondrag ? "true" : undefined}', 'draggable="true"', "draggable=true"],
        )

    def test_files_out_and_off_pass(self):
        markup = """
          <img src={url} alt="" draggable="false" />
          <li draggable={!transport.filesOut && !row.draft}>
        """
        self.assertEqual(check_drag.offending(markup), [])


if __name__ == "__main__":
    unittest.main()
