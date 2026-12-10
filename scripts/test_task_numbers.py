import json
import sqlite3
import tempfile
import unittest
from pathlib import Path

import task_numbers as tn

SCHEMA = """
CREATE TABLE agent_sessions (id TEXT PRIMARY KEY, project_id TEXT, info TEXT, agent_session TEXT);
CREATE TABLE agent_messages (id INTEGER PRIMARY KEY, session_id TEXT, message TEXT);
CREATE TABLE audit (seq INTEGER PRIMARY KEY AUTOINCREMENT, at_ms INTEGER, project_id TEXT,
    session_id TEXT, event TEXT);
CREATE TABLE orchestration (key TEXT PRIMARY KEY, value TEXT);
"""

MIN = 60_000
BASE = 1_700_000_000_000


def user(text, sender, at):
    return {"kind": "user_text", "text": text, "from": sender, "at_ms": BASE + at}


def said(text, at):
    return {"kind": "assistant_text", "text": text, "at_ms": BASE + at}


END = {"kind": "turn_end", "usage": {"input_tokens": 1, "output_tokens": 1}}


class TaskNumbersTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = Path(self.dir.name) / "store.sqlite3"
        db = sqlite3.connect(self.path)
        db.executescript(SCHEMA)
        self.db = db

    def tearDown(self):
        self.db.close()
        self.dir.cleanup()

    def session(self, sid, messages, usage, cli=None, **info):
        info = {"id": sid, "title": sid, "usage": usage, **info}
        self.db.execute(
            "INSERT INTO agent_sessions VALUES (?, 'p1', ?, ?)",
            (sid, json.dumps(info), cli),
        )
        for m in messages:
            self.db.execute(
                "INSERT INTO agent_messages (session_id, message) VALUES (?, ?)",
                (sid, json.dumps(m)),
            )

    def decide(self, sid, at, event):
        self.db.execute(
            "INSERT INTO audit (at_ms, project_id, session_id, event) VALUES (?, 'p1', ?, ?)",
            (at, sid, json.dumps(event)),
        )

    def part(self, key, value):
        self.db.execute(
            "INSERT INTO orchestration VALUES (?, ?)", (key, json.dumps(value))
        )

    def split_task(self):
        self.session(
            "lead",
            [
                user("Fix the login page", "person", 0),
                said("Starting two agents", 1 * MIN),
                END,
                user(
                    "Ovra: Worker a asked for review.\nagent_id is a.", "ovra", 10 * MIN
                ),
                said("a is done", 11 * MIN),
                END,
                user(
                    "Ovra: Worker b asked for review.\nagent_id is b.", "ovra", 20 * MIN
                ),
                user("also check mobile", "person", 20 * MIN),
                said("ok", 22 * MIN),
                END,
            ],
            {"input_tokens": 1000, "output_tokens": 100, "cost_micro_usd": 50_000},
            started_ms=BASE,
            active_ms=BASE + 22 * MIN,
            model={"id": "opus"},
        )
        self.session(
            "a",
            [user("Do the form", "coordinator", 1 * MIN), said("done", 9 * MIN), END],
            {"input_tokens": 500, "output_tokens": 50, "cost_micro_usd": 20_000},
            cli="cli-a",
        )
        self.session(
            "b",
            [
                user("Do the styles", "coordinator", 1 * MIN),
                said("done", 5 * MIN),
                END,
                user("the button is still red", "coordinator", 12 * MIN),
                said("fixed", 19 * MIN),
                END,
            ],
            {"input_tokens": 700, "output_tokens": 70, "cost_micro_usd": 30_000},
        )
        self.part(
            "tasks",
            {
                "tasks": [
                    {
                        "id": "t1",
                        "project": "p1",
                        "coordinator": "lead",
                        "workers": [{"session": "a"}, {"session": "b"}],
                    }
                ],
                "tasks_made": 1,
            },
        )
        self.decide(
            "a",
            30 * MIN,
            {"kind": "review_decided", "review": "r1", "action": "approved"},
        )
        self.decide(
            "b",
            31 * MIN,
            {"kind": "review_decided", "review": "r2", "action": "rejected"},
        )
        self.decide(
            "b",
            32 * MIN,
            {"kind": "review_decided", "review": "r2", "action": "undone_reject"},
        )
        self.decide(
            "b",
            33 * MIN,
            {
                "kind": "review_decided",
                "review": "r2",
                "action": "coordinator_discarded",
            },
        )
        self.decide(
            "a",
            2 * MIN,
            {
                "kind": "tool_decided",
                "tool": "Bash",
                "allowed": True,
                "by": {"kind": "person"},
            },
        )
        self.decide(
            "a",
            3 * MIN,
            {
                "kind": "tool_decided",
                "tool": "Read",
                "allowed": True,
                "by": {"kind": "policy", "rule": "x"},
            },
        )

    def test_a_split_task_counts_tokens_time_handoffs_rework_and_decisions(self):
        self.split_task()
        self.db.commit()
        cli = {
            "cli-a": {
                "session_id": "cli-a",
                "usage": {
                    "main": {"opus": {"input_tokens": 9}},
                    "subagents": {"haiku": {"input_tokens": 300, "output_tokens": 20}},
                },
                "subagent_files": 2,
            }
        }
        [t] = tn.tasks(tn.open_ro(self.path), cli)
        self.assertEqual(t.task, "t1")
        self.assertEqual(t.kind, "split")
        self.assertEqual(t.model, "opus")
        self.assertEqual(t.agents, 2)
        self.assertEqual((t.tokens_in, t.tokens_out), (2200, 220))
        self.assertEqual(t.cost_usd, 0.1)
        self.assertEqual((t.subagent_tokens, t.subagents), (320, 2))
        self.assertEqual(t.wall_min, 22.0)
        # lead 1+1+2, a 8, b 4+7
        self.assertEqual(t.busy_min, 23.0)
        self.assertEqual((t.handoffs_down, t.handoffs_up), (3, 2))
        self.assertEqual(t.rework, 1)
        self.assertEqual((t.kept, t.discarded, t.kept_by_person), (1, 1, 1))
        self.assertEqual((t.person_messages, t.person_allows), (2, 1))

    def test_a_session_outside_any_task_is_its_own_row(self):
        self.session(
            "d",
            [
                user("rename x", "person", 0),
                said("done", MIN),
                END,
                user("and y", "person", 2 * MIN),
                said("ok", 3 * MIN),
                END,
            ],
            {"input_tokens": 10, "output_tokens": 1},
            mode="direct",
        )
        self.db.commit()
        [t] = tn.tasks(tn.open_ro(self.path), {})
        self.assertEqual((t.task, t.kind, t.agents), ("session:d", "direct", 0))
        self.assertEqual(t.turns, 2)
        self.assertEqual(t.person_messages, 2)

    def test_coordinator_lines_say_what_each_became(self):
        log = {
            "entries": [
                {"id": 1, "at_ms": 0, "kind": "you", "text": "what changed today?"},
                {
                    "id": 2,
                    "at_ms": 1,
                    "kind": "reply",
                    "reply_to": 1,
                    "text": "Three commits.",
                },
                {"id": 3, "at_ms": 5000, "kind": "you", "text": "make a deck"},
                {
                    "id": 4,
                    "at_ms": 5001,
                    "kind": "reply",
                    "reply_to": 3,
                    "text": "For whom?",
                },
                {"id": 5, "at_ms": 9000, "kind": "you", "text": "investors"},
                {
                    "id": 6,
                    "at_ms": 9001,
                    "kind": "started",
                    "reply_to": 5,
                    "task": "t1",
                    "session": "lead",
                },
            ]
        }
        self.part("coordinator/p1", log)
        self.db.commit()
        rs = tn.routes(tn.open_ro(self.path))
        self.assertEqual([r["became"] for r in rs], [["answer"], ["answer"], ["task"]])
        self.assertEqual([r["asked_back"] for r in rs], [False, True, False])
        self.assertEqual(rs[1]["next_text"], "investors")
        self.assertEqual(rs[1]["next_after_s"], 4)
        s = tn.summary([], rs)
        self.assertEqual(s["lines_became"], {"answer": 2, "task": 1})

    def test_a_task_whose_sessions_are_gone_comes_from_the_numbers_ovra_kept(self):
        self.part(
            "numbers/t9",
            {
                "task": "t9",
                "project": "p1",
                "title": "Old",
                "solo": True,
                "sessions": ["gone"],
                "started_ms": BASE,
                "last_ms": BASE + 30 * MIN,
                "busy_ms": 6 * MIN,
                "agents": 1,
                "turns": 3,
                "tokens_in": 10,
                "tokens_out": 2,
                "helper_tokens": 4,
                "cost_micro_usd": 1_500_000,
                "rework": 1,
                "person_messages": 2,
            },
        )
        self.decide(
            "gone",
            BASE,
            {"kind": "review_decided", "review": "r9", "action": "rejected"},
        )
        self.db.commit()
        [t] = tn.tasks(tn.open_ro(self.path), {})
        self.assertEqual(
            (t.task, t.kind, t.wall_min, t.busy_min), ("t9", "solo", 30.0, 6.0)
        )
        self.assertEqual((t.subagent_tokens, t.cost_usd, t.rework), (4, 1.5, 1))
        self.assertEqual((t.kept, t.discarded), (0, 1))

    def test_features_name_the_tools_no_task_called(self):
        self.session(
            "w",
            [
                {
                    "kind": "tool_use",
                    "id": "1",
                    "name": "mcp__ovra__spawn_agent",
                    "input": {},
                },
                {"kind": "tool_use", "id": "2", "name": "Bash", "input": {}},
                {"kind": "tool_use", "id": "3", "name": "Bash", "input": {}},
            ],
            {},
        )
        self.decide(
            "w",
            BASE,
            {"kind": "tool_decided", "tool": "Bash", "by": {"kind": "person"}},
        )
        self.db.commit()
        tools = Path(self.dir.name) / "tools.json"
        tools.write_text(
            json.dumps(
                [
                    {"name": "spawn_agent", "group": "lead"},
                    {"name": "sim_tap", "group": "simulator"},
                ]
            )
        )
        f = tn.usage_of_features(tn.open_ro(self.path), tools)
        self.assertEqual(f["tool_calls"], {"Bash": 2, "spawn_agent": 1})
        self.assertEqual(
            f["ovra_tools_unused"], [{"tool": "sim_tap", "group": "simulator"}]
        )
        self.assertEqual(f["ovra_groups_used"], {"lead": "1/1", "simulator": "0/1"})
        self.assertEqual(f["activity_kinds"], {"tool_decided": 1})

    def test_the_store_is_never_written(self):
        self.split_task()
        self.db.commit()
        db = tn.open_ro(self.path)
        with self.assertRaises(sqlite3.OperationalError):
            db.execute("DELETE FROM agent_sessions")


if __name__ == "__main__":
    unittest.main()
