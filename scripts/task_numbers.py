#!/usr/bin/env python3
"""Numbers for each task Ovra ran, read from a copy of its store.

The baseline before changes to how tasks run (docs/specs/task-numbers.md):
tokens, time, handoffs between agents, rework, Keep/Discard and the
person's own steps, per task, plus what each Coordinator line became.

    python3 scripts/task_numbers.py STORE.sqlite3 [--claude FILE] [--days N]
        [--out DIR]

STORE is a copy of Ovra's `projects.sqlite3` (make it with sqlite3's
`.backup`, which reads the WAL too); it is opened read only. `--claude`
takes a summary of Claude's own transcripts, one JSON line per CLI
session: {"session_id", "usage": {"main"|"subagents": {model: {input_tokens,
output_tokens, cache_read_input_tokens, cache_creation_input_tokens}}},
"subagent_files"}, for tokens that subagents spent. `--out`
writes `tasks.jsonl`, `tasks.csv`, `routes.jsonl`, `summary.json` and
`features.json` (which tools and features were used at all)
there; without it the summary goes to stdout.

Nothing here writes to the store, starts an agent or sends anything.
"""

from __future__ import annotations

import argparse
import csv
import json
import sqlite3
import statistics
import sys
from collections import defaultdict
from dataclasses import asdict, dataclass, field
from pathlib import Path

# Review actions in the audit log, by what they leave.
KEEPS = {"approved", "auto_kept", "partly_approved", "coordinator_kept", "taken"}
DISCARDS = {"rejected", "coordinator_discarded"}
UNDOES = {"undone_keep", "undone_reject", "undone_take"}
# Who decided a tool call by hand.
BY_HAND = {"person", "phone"}
# Coordinator lines that settle a person's line, and what each means.
ROUTES = {
    "reply": "answer",
    "started": "task",
    "forwarded": "to_task",
    "not_started": "not_started",
    "handed_to": "handed",
    "proposed": "proposed",
    "next": "task",
}


@dataclass
class Task:
    task: str
    project: str
    title: str = ""
    kind: str = "split"  # split, solo, direct, research, other
    model: str = ""
    started_ms: int = 0
    last_ms: int = 0
    wall_min: float = 0.0
    busy_min: float = 0.0
    agents: int = 0
    turns: int = 0
    tokens_in: int = 0
    tokens_out: int = 0
    cost_usd: float = 0.0
    subagent_tokens: int = 0
    subagents: int = 0
    handoffs_down: int = 0
    handoffs_up: int = 0
    rework: int = 0
    changes_asked: int = 0
    kept: int = 0
    discarded: int = 0
    kept_by_person: int = 0
    person_messages: int = 0
    person_allows: int = 0
    sessions: list[str] = field(default_factory=list)


def open_ro(path: Path) -> sqlite3.Connection:
    db = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    return db


def orchestration(db: sqlite3.Connection) -> dict:
    """The saved orchestration parts as one document (core `saved::joined`)."""
    doc: dict = {}
    rows = db.execute("SELECT key, value FROM orchestration").fetchall()
    for key, value in sorted(rows, key=lambda r: r[0] != "all"):
        v = json.loads(value)
        if key == "all":
            doc = v
        elif key in ("tasks", "reviews"):
            doc.update(v)
        elif "/" in key:
            name, entry = key.split("/", 1)
            doc.setdefault(name, {})[entry] = v
        else:
            doc[key] = v
    return doc


def sessions(db: sqlite3.Connection) -> dict[str, dict]:
    out = {}
    for row in db.execute(
        "SELECT id, project_id, info, agent_session FROM agent_sessions"
    ):
        info = json.loads(row["info"])
        info["_project"] = row["project_id"]
        info["_cli"] = row["agent_session"]
        out[row["id"]] = info
    return out


@dataclass
class Walk:
    """What one session's transcript shows."""

    turns: int = 0
    busy_ms: int = 0
    first_ms: int = 0
    last_ms: int = 0
    from_person: int = 0
    from_lead: int = 0
    from_ovra_workers: int = 0
    # Turns another started after the session's first turn ended.
    later_by_person: int = 0
    later_by_lead: int = 0


def walk(db: sqlite3.Connection, session: str) -> Walk:
    w = Walk()
    in_user = False
    ended_once = False
    turn_start = 0
    turn_last = 0
    rows = db.execute(
        "SELECT message FROM agent_messages WHERE session_id = ? ORDER BY id",
        (session,),
    )
    for (raw,) in rows:
        m = json.loads(raw)
        kind = m.get("kind")
        at = m.get("at_ms") or 0
        if at:
            w.first_ms = w.first_ms or at
            w.last_ms = max(w.last_ms, at)
        if kind == "user_text":
            sender = m.get("from", "unknown")
            text = m.get("text", "")
            if sender == "person":
                w.from_person += 1
            elif sender == "coordinator":
                w.from_lead += 1
            elif sender == "ovra" and text.startswith("Ovra: Worker "):
                w.from_ovra_workers += 1
            if not in_user:
                w.turns += 1
                if turn_start and turn_last > turn_start:
                    w.busy_ms += turn_last - turn_start
                turn_start, turn_last = at, at
                if ended_once:
                    if sender == "person":
                        w.later_by_person += 1
                    elif sender == "coordinator":
                        w.later_by_lead += 1
            in_user = True
            continue
        in_user = False
        if at:
            turn_last = max(turn_last, at)
        if kind == "turn_end":
            ended_once = True
            if turn_start and turn_last > turn_start:
                w.busy_ms += turn_last - turn_start
            turn_start = turn_last = 0
    if turn_start and turn_last > turn_start:
        w.busy_ms += turn_last - turn_start
    return w


def audit(db: sqlite3.Connection) -> dict[str, list[dict]]:
    """Review and tool decisions by session."""
    out: dict[str, list[dict]] = defaultdict(list)
    rows = db.execute(
        "SELECT at_ms, session_id, event FROM audit WHERE session_id IS NOT NULL ORDER BY seq"
    )
    for at, session, raw in rows:
        e = json.loads(raw)
        if e.get("kind") in ("review_decided", "tool_decided"):
            e["_at"] = at
            out[session].append(e)
    return out


def decisions(events: list[dict]) -> tuple[int, int, int, int, int]:
    """Kept, discarded, kept by the person, changes asked, tool calls allowed by hand."""
    last: dict[str, str] = {}
    by: dict[str, str] = {}
    asked = allows = 0
    for e in events:
        if e["kind"] == "tool_decided":
            if (e.get("by") or {}).get("kind") in BY_HAND:
                allows += 1
            continue
        action = e.get("action", "")
        review = e.get("review", "")
        if action == "changes_asked":
            asked += 1
        elif action in KEEPS or action in DISCARDS:
            last[review] = action
            by[review] = (
                "coordinator"
                if action.startswith(("coordinator_", "auto_"))
                else "person"
            )
        elif action in UNDOES:
            last.pop(review, None)
    kept = sum(a in KEEPS for a in last.values())
    discarded = sum(a in DISCARDS for a in last.values())
    by_person = sum(a in KEEPS and by[r] == "person" for r, a in last.items())
    return kept, discarded, by_person, asked, allows


def claude_sessions(path: Path | None) -> dict[str, dict]:
    if not path:
        return {}
    out = {}
    for line in path.read_text().splitlines():
        if line.strip():
            s = json.loads(line)
            out[s["session_id"]] = s
    return out


def subagent_tokens(summary: dict) -> tuple[int, int]:
    """Tokens subagents spent in one CLI session, and how many there were."""
    total = 0
    by_model = (summary.get("usage") or {}).get("subagents") or {}
    for usage in by_model.values():
        total += sum(
            usage.get(k, 0)
            for k in (
                "input_tokens",
                "output_tokens",
                "cache_read_input_tokens",
                "cache_creation_input_tokens",
            )
        )
    return total, summary.get("subagent_files", 0)


def kind_of(entry: dict | None, info: dict) -> str:
    if entry is not None:
        return "solo" if entry.get("solo") else "split"
    mode = info.get("mode")
    if mode == "direct":
        return "direct"
    if mode == "research" or info.get("research"):
        return "research"
    return "other"


def model_of(info: dict) -> str:
    model = info.get("model")
    if isinstance(model, dict):
        return model.get("id") or model.get("name") or json.dumps(model)
    return model or ""


def tasks(db: sqlite3.Connection, cli: dict[str, dict]) -> list[Task]:
    doc = orchestration(db)
    infos = sessions(db)
    decided = audit(db)
    out: list[Task] = []
    owned: set[str] = set()
    groups: list[tuple[str, dict | None, list[str], str | None]] = []
    for entry in doc.get("tasks", []):
        workers = [w["session"] for w in entry.get("workers", [])]
        lead = None if entry.get("solo") else entry["coordinator"]
        ids = ([lead] if lead else []) + workers
        groups.append((entry["id"], entry, ids, lead))
        owned.update(ids)
    # Sessions outside a task: In this folder, research, and tasks whose
    # entry is gone. Each counts as its own task.
    for sid, info in infos.items():
        if sid not in owned:
            groups.append((f"session:{sid}", None, [sid], None))
    for task_id, entry, ids, lead in groups:
        present = [s for s in ids if s in infos]
        if not present:
            continue
        head = infos[lead] if lead in infos else infos[present[0]]
        t = Task(
            task=task_id,
            project=head["_project"],
            title=(head.get("title") or "")[:80],
            kind=kind_of(entry, head),
            model=model_of(head),
            agents=len(entry.get("workers", [])) if entry else 0,
            sessions=present,
        )
        starts, lasts = [], []
        events: list[dict] = []
        for sid in present:
            info = infos[sid]
            usage = info.get("usage") or {}
            t.tokens_in += usage.get("input_tokens", 0)
            t.tokens_out += usage.get("output_tokens", 0)
            t.cost_usd += (usage.get("cost_micro_usd") or 0) / 1e6
            w = walk(db, sid)
            t.turns += w.turns
            t.busy_min += (usage.get("busy_ms") or w.busy_ms) / 60000
            t.person_messages += w.from_person
            if sid == lead:
                t.handoffs_up += w.from_ovra_workers
            else:
                t.handoffs_down += w.from_lead
                t.rework += w.later_by_lead + (w.later_by_person if lead is None else 0)
            starts += [x for x in (info.get("started_ms"), w.first_ms) if x]
            lasts += [x for x in (info.get("active_ms"), w.last_ms) if x]
            events += decided.get(sid, [])
            summary = cli.get(info.get("_cli") or "")
            if not summary:
                t.subagent_tokens += usage.get("helper_tokens", 0)
            else:
                tokens, files = subagent_tokens(summary)
                t.subagent_tokens += tokens
                t.subagents += files
        t.kept, t.discarded, t.kept_by_person, t.changes_asked, t.person_allows = (
            decisions(sorted(events, key=lambda e: e["_at"]))
        )
        t.rework += t.changes_asked
        t.started_ms = min(starts) if starts else 0
        t.last_ms = max(lasts) if lasts else 0
        t.wall_min = round(max(0, t.last_ms - t.started_ms) / 60000, 1)
        t.busy_min = round(t.busy_min, 1)
        t.cost_usd = round(t.cost_usd, 4)
        out.append(t)
    # Tasks whose sessions Ovra forgot: the numbers it kept for them.
    seen = {t.task for t in out}
    for task_id, n in (doc.get("numbers") or {}).items():
        if task_id in seen:
            continue
        t = Task(
            task=task_id, project=n.get("project", ""), title=n.get("title", "")[:80]
        )
        t.kind = "solo" if n.get("solo") else "split"
        t.model = n.get("model") or ""
        t.sessions = n.get("sessions", [])
        t.started_ms, t.last_ms = n.get("started_ms", 0), n.get("last_ms", 0)
        t.wall_min = round(max(0, t.last_ms - t.started_ms) / 60000, 1)
        t.busy_min = round(n.get("busy_ms", 0) / 60000, 1)
        for name in (
            "agents",
            "turns",
            "tokens_in",
            "tokens_out",
            "handoffs_down",
            "handoffs_up",
        ):
            setattr(t, name, n.get(name, 0))
        t.subagent_tokens = n.get("helper_tokens", 0)
        t.cost_usd = round(n.get("cost_micro_usd", 0) / 1e6, 4)
        t.person_messages = n.get("person_messages", 0)
        events = sorted(
            (e for s in t.sessions for e in decided.get(s, [])), key=lambda e: e["_at"]
        )
        t.kept, t.discarded, t.kept_by_person, t.changes_asked, t.person_allows = (
            decisions(events)
        )
        t.rework = n.get("rework", 0) + t.changes_asked
        out.append(t)
    return sorted(out, key=lambda t: t.started_ms)


def routes(db: sqlite3.Connection) -> list[dict]:
    """What each of the person's Coordinator lines became, with the next line."""
    doc = orchestration(db)
    out = []
    for project, log in (doc.get("coordinator") or {}).items():
        entries = log.get("entries", [])
        settled: dict[int, list[str]] = defaultdict(list)
        for e in entries:
            route = ROUTES.get(e.get("kind"))
            if route and "reply_to" in e:
                settled[e["reply_to"]].append(route)
            if e.get("kind") == "reply" and "reply_to" in e:
                settled.setdefault(-e["reply_to"], []).append(e.get("text", "")[:400])
        mine = [e for e in entries if e.get("kind") in ("you", "handed")]
        for i, e in enumerate(mine):
            nxt = mine[i + 1] if i + 1 < len(mine) else None
            got = settled.get(e["id"], [])
            reply = (settled.get(-e["id"]) or [""])[0]
            out.append(
                {
                    "project": project,
                    "line": e["id"],
                    "at_ms": e.get("at_ms", 0),
                    "text": e.get("text", "")[:600],
                    "edited": bool(e.get("edited")),
                    "became": sorted(set(got)) or ["nothing"],
                    "asked_back": bool(reply) and reply.rstrip().endswith("?"),
                    "reply": reply,
                    "next_text": (nxt or {}).get("text", "")[:300],
                    "next_after_s": round(
                        ((nxt or {}).get("at_ms", 0) - e.get("at_ms", 0)) / 1000
                    )
                    if nxt
                    else None,
                }
            )
    return out


def usage_of_features(db: sqlite3.Connection, tools_file: Path | None) -> dict:
    """How often agents called each tool, which of Ovra's own tools no task
    ever called, and how often each kind of activity-log entry and
    Coordinator line occurs: the candidates for Labs or an extension."""
    calls: dict[str, int] = defaultdict(int)
    sessions_by: dict[str, set] = defaultdict(set)
    rows = db.execute(
        "SELECT session_id, message FROM agent_messages WHERE message LIKE '%\"tool_use\"%'"
    )
    for session, raw in rows:
        m = json.loads(raw)
        if m.get("kind") != "tool_use":
            continue
        name = m.get("name", "")
        short = name.rsplit("__", 1)[-1] if name.startswith("mcp__") else name
        calls[short] += 1
        sessions_by[short].add(session)
    ovra = []
    if tools_file and tools_file.exists():
        ovra = [
            (t["name"], t.get("group", "")) for t in json.loads(tools_file.read_text())
        ]
    unused = [{"tool": n, "group": g} for n, g in ovra if calls.get(n, 0) == 0]
    audit_kinds: dict[str, int] = defaultdict(int)
    for (raw,) in db.execute("SELECT event FROM audit"):
        audit_kinds[json.loads(raw).get("kind", "?")] += 1
    said: dict[str, int] = defaultdict(int)
    for log in (orchestration(db).get("coordinator") or {}).values():
        for e in log.get("entries", []):
            said[e.get("kind", "?")] += 1
    by_group: dict[str, list[int]] = defaultdict(lambda: [0, 0])
    for n, g in ovra:
        by_group[g][0] += 1
        by_group[g][1] += calls.get(n, 0) > 0
    return {
        "tool_calls": dict(sorted(calls.items(), key=lambda kv: -kv[1])),
        "tool_sessions": {k: len(v) for k, v in sessions_by.items()},
        "ovra_tools": len(ovra),
        "ovra_tools_unused": unused,
        "ovra_groups_used": {g: f"{u}/{n}" for g, (n, u) in sorted(by_group.items())},
        "activity_kinds": dict(sorted(audit_kinds.items())),
        "coordinator_kinds": dict(sorted(said.items())),
    }


def summary(ts: list[Task], rs: list[dict]) -> dict:
    def med(xs):
        xs = [x for x in xs if x is not None]
        return round(statistics.median(xs), 1) if xs else None

    by_kind: dict[str, dict] = {}
    for kind in sorted({t.kind for t in ts}):
        k = [t for t in ts if t.kind == kind]
        decided = sum(t.kept + t.discarded for t in k)
        by_kind[kind] = {
            "tasks": len(k),
            "median_wall_min": med([t.wall_min for t in k]),
            "median_busy_min": med([t.busy_min for t in k]),
            "median_tokens_k": med([(t.tokens_in + t.tokens_out) / 1000 for t in k]),
            "median_cost_usd": med([t.cost_usd for t in k]),
            "median_agents": med([t.agents for t in k]),
            "median_handoffs": med([t.handoffs_down + t.handoffs_up for t in k]),
            "tasks_with_rework": sum(t.rework > 0 for t in k),
            "discard_share": round(sum(t.discarded for t in k) / decided, 3)
            if decided
            else None,
            "median_person_steps": med(
                [t.person_messages + t.person_allows for t in k]
            ),
            "subagent_tokens_k": round(sum(t.subagent_tokens for t in k) / 1000),
        }
    became: dict[str, int] = defaultdict(int)
    for r in rs:
        for b in r["became"]:
            became[b] += 1
    return {
        "tasks": len(ts),
        "from": min((t.started_ms for t in ts if t.started_ms), default=0),
        "to": max((t.last_ms for t in ts), default=0),
        "by_kind": by_kind,
        "coordinator_lines": len(rs),
        "lines_became": dict(sorted(became.items())),
        "lines_asked_back": sum(r["asked_back"] for r in rs),
        "lines_edited": sum(r["edited"] for r in rs),
    }


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("store", type=Path)
    p.add_argument("--claude", type=Path)
    p.add_argument(
        "--days", type=int, default=0, help="only tasks started in the last N days"
    )
    p.add_argument("--out", type=Path)
    p.add_argument(
        "--tools",
        type=Path,
        default=Path(__file__).resolve().parent.parent
        / "crates"
        / "mcp-server"
        / "src"
        / "tools.json",
        help="Ovra's tool list, to name the tools no task called",
    )
    a = p.parse_args(argv)
    db = open_ro(a.store)
    ts = tasks(db, claude_sessions(a.claude))
    rs = routes(db)
    if a.days:
        since = max((t.last_ms for t in ts), default=0) - a.days * 86_400_000
        ts = [t for t in ts if t.started_ms >= since]
        rs = [r for r in rs if r["at_ms"] >= since]
    s = summary(ts, rs)
    if not a.out:
        json.dump(s, sys.stdout, indent=1)
        print()
        return 0
    a.out.mkdir(parents=True, exist_ok=True)
    with (a.out / "tasks.jsonl").open("w") as f:
        for t in ts:
            f.write(json.dumps(asdict(t)) + "\n")
    with (a.out / "tasks.csv").open("w", newline="") as f:
        cols = [k for k in asdict(Task("", "")) if k != "sessions"]
        w = csv.DictWriter(f, fieldnames=cols, extrasaction="ignore")
        w.writeheader()
        for t in ts:
            w.writerow(asdict(t))
    with (a.out / "routes.jsonl").open("w") as f:
        for r in rs:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    (a.out / "summary.json").write_text(json.dumps(s, indent=1) + "\n")
    (a.out / "features.json").write_text(
        json.dumps(usage_of_features(db, a.tools), indent=1) + "\n"
    )
    print(json.dumps(s, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
