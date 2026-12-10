import json
import pathlib
import unittest

CASES = (
    pathlib.Path(__file__).resolve().parent.parent / "agents" / "evals" / "routes.jsonl"
)


class RouteCasesTest(unittest.TestCase):
    def test_every_case_names_a_project_an_ask_and_one_known_route(self):
        cases = [
            json.loads(line) for line in CASES.read_text().splitlines() if line.strip()
        ]
        self.assertGreaterEqual(len(cases), 10)
        ids = [c["id"] for c in cases]
        self.assertEqual(len(ids), len(set(ids)), "ids are unique")
        for c in cases:
            self.assertIn(c["project"], {"ios", "backend", "docs"}, c["id"])
            self.assertIn(
                c["expect"], {"answer", "task", "ask_back", "to_task"}, c["id"]
            )
            self.assertTrue(c["say"].strip(), c["id"])
            self.assertTrue(
                all(isinstance(b, str) and b for b in c.get("before", [])), c["id"]
            )
        routes = {c["expect"] for c in cases}
        self.assertTrue(
            {"answer", "task", "ask_back"} <= routes, "each route is checked"
        )


if __name__ == "__main__":
    unittest.main()
