"""Tests for check_first_script.py: python3 -B -m unittest discover -s scripts"""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_first_script  # noqa: E402


def chains(files):
    return check_first_script.heavy_chains("src/main.ts", files.__getitem__, files.__contains__)


class HeavyChains(unittest.TestCase):
    def test_a_static_import_chain_to_codemirror_is_named(self):
        files = {
            "src/main.ts": 'import App from "./App.svelte";\n',
            "src/App.svelte": '<script lang="ts">\nimport { view } from "./editor/view";\n</script>\n<p></p>\n',
            "src/editor/view.ts": 'import {\n  EditorView,\n} from "@codemirror/view";\n',
        }
        self.assertEqual(chains(files), ["src/main.ts > src/App.svelte > src/editor/view.ts > @codemirror/view"])

    def test_type_imports_dynamic_imports_and_comments_are_not_followed(self):
        files = {
            "src/main.ts": (
                'import type { EditorView } from "@codemirror/view";\n'
                'export type { Text } from "@codemirror/state";\n'
                '// import { x } from "@codemirror/lint";\n'
                'const engine = () => import("./engine");\n'
                'import { load } from "./load";\n'
            ),
            "src/load.ts": 'export { a } from "../lib/a";\n',
            "lib/a.ts": "export const a = 1;\n",
            "src/engine.ts": 'import "@codemirror/view";\n',
        }
        self.assertEqual(chains(files), [])

    def test_a_reexport_and_a_bare_import_are_followed(self):
        files = {
            "src/main.ts": 'export * from "./engine";\n',
            "src/engine/index.ts": 'import "@lezer/common";\n',
        }
        self.assertEqual(chains(files), ["src/main.ts > src/engine/index.ts > @lezer/common"])


if __name__ == "__main__":
    unittest.main()
