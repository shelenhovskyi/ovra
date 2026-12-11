#!/usr/bin/env python3
"""Drive the Ovra app running on this computer without pressing on its window.

For the person's maintenance agents (Claude Code in their terminal):
`just ctl status`, `just ctl archive <session>`, ... (docs/specs/control-socket.md).
It speaks to the app's control socket, `<app data>/run/control.sock`, which
only this user can open and which takes only a short list of requests.
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import sys
from pathlib import Path

APP_ID = "dev.ovra.app"


class Refused(Exception):
    """The app said no, or could not be reached; the message says why."""


def data_dir(env: dict[str, str] | None = None, platform: str = sys.platform) -> Path:
    """Where the app keeps its data: as Tauri's app_data_dir names it."""
    env = os.environ if env is None else env
    if env.get("OVRA_DATA_DIR"):
        return Path(env["OVRA_DATA_DIR"])
    home = Path(env.get("HOME", "~")).expanduser()
    if platform == "darwin":
        return home / "Library" / "Application Support" / APP_ID
    base = env.get("XDG_DATA_HOME") or str(home / ".local" / "share")
    return Path(base) / APP_ID


class Client:
    """One connection to the control socket; requests go one after another."""

    def __init__(self, path: Path, timeout: float = 30.0):
        self.path = path
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(timeout)
        try:
            self.sock.connect(str(path))
        except (FileNotFoundError, ConnectionRefusedError) as e:
            self.sock.close()
            raise Refused(f"Ovra is not running here (nothing answers at {path}).") from e
        self.reader = self.sock.makefile("rb")
        self.next_id = 1

    def call(self, method: str, params: dict | None = None):
        frame = {"id": self.next_id, "method": method}
        if params is not None:
            frame["params"] = params
        self.next_id += 1
        self.sock.sendall((json.dumps(frame) + "\n").encode())
        line = self.reader.readline()
        if not line:
            raise Refused("Ovra closed the connection.")
        reply = json.loads(line)
        if "error" in reply:
            raise Refused(reply["error"].get("message", "refused"))
        result = reply.get("result")
        # A core answer is {"type": ..., "data": ...}; a control one is plain.
        if isinstance(result, dict) and "type" in result:
            return result.get("data")
        return result

    def close(self):
        self.reader.close()
        self.sock.close()


def board(client: Client, everything: bool) -> list[dict]:
    """The projects the window shows (all with `everything`), each with its tasks."""
    projects = client.call("projects.list") or []
    shown = client.call("projects.shown") or {"projects": [], "hidden": []}
    open_ids = shown.get("projects", [])
    hidden = set(shown.get("hidden", []))
    by_id = {p["id"]: p for p in projects}
    order = [i for i in open_ids if i in by_id]
    if everything:
        order += [p["id"] for p in projects if p["id"] not in open_ids]
    out = []
    for pid in order:
        project = by_id[pid]
        sessions = client.call("agents.list", {"project": pid}) or []
        tasks = client.call("orchestration.list", {"project": pid}) or []
        out.append({
            "project": project,
            "open": pid in open_ids,
            "sessions": sessions,
            "tasks": tasks,
            "archived": sorted(s["id"] for s in sessions if s["id"] in hidden),
        })
    return out


def render(blocks: list[dict]) -> str:
    """Plain lines: each project, its tasks' leads, their parts indented."""
    lines = []
    for block in blocks:
        p = block["project"]
        where = "" if block["open"] else "  (not open in the window)"
        lines.append(f"{p['id']}  {p['name']}  {p['root']}{where}")
        archived = set(block["archived"])
        task_of = {}
        parts = {}
        for task in block["tasks"]:
            workers = [w["session"] for w in task.get("workers", [])]
            lead = task.get("coordinator") or (workers[0] if workers else None)
            if lead:
                task_of[lead] = task["id"]
                parts[lead] = [w for w in workers if w != lead]
        part_ids = {w for ws in parts.values() for w in ws}
        by_id = {s["id"]: s for s in block["sessions"]}

        def row(s, indent):
            state = s.get("status", {}).get("state", "?")
            marks = []
            if s["id"] in task_of:
                marks.append(f"task {task_of[s['id']]}")
            if s["id"] in archived:
                marks.append("archived")
            tail = f"  [{', '.join(marks)}]" if marks else ""
            lines.append(f"{indent}{s['id']}  {state}  {s.get('title') or 'New task'}{tail}")

        for s in block["sessions"]:
            if s["id"] in part_ids:
                continue
            row(s, "  ")
            for w in parts.get(s["id"], []):
                if w in by_id:
                    row(by_id[w], "    ")
    return "\n".join(lines)


def stop(client: Client, session: str) -> str:
    """Stops the task `session` leads, or the one agent."""
    for block in board(client, everything=True):
        for task in block["tasks"]:
            workers = [w["session"] for w in task.get("workers", [])]
            lead = task.get("coordinator") or (workers[0] if workers else None)
            if lead == session:
                client.call("orchestration.stop", {"task": task["id"]})
                return f"stopped task {task['id']}"
    client.call("agents.stop", {"session": session})
    return f"stopped {session}"


def run(argv: list[str], client_for=None) -> str:
    parser = argparse.ArgumentParser(prog="just ctl", description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    status = sub.add_parser("status", help="projects open in the window and their tasks")
    status.add_argument("--all", action="store_true", help="also projects not open in the window")
    status.add_argument("--json", action="store_true")
    for name, what in (("archive", "Archive tasks (a working one: stop it first)"),
                       ("unarchive", "bring archived tasks back to the list")):
        p = sub.add_parser(name, help=what)
        p.add_argument("sessions", nargs="+")
    p = sub.add_parser("close-project", help="close a project's block (files and tasks stay)")
    p.add_argument("projects", nargs="+")
    p = sub.add_parser("stop", help="stop a task (by its lead's session) or one agent")
    p.add_argument("sessions", nargs="+")
    p = sub.add_parser("restart", help="quit Ovra and start the build now on disk")
    p.add_argument("--even-if-working", action="store_true",
                   help="restart although agents work; they go on after")
    p = sub.add_parser("call", help="one allowed request, as JSON")
    p.add_argument("method")
    p.add_argument("params", nargs="?", default=None)
    args = parser.parse_args(argv)

    connect = client_for or (lambda: Client(data_dir() / "run" / "control.sock"))
    client = connect()
    try:
        if args.command == "status":
            blocks = board(client, args.all)
            return json.dumps(blocks, indent=2) if args.json else render(blocks)
        if args.command in ("archive", "unarchive"):
            return "\n".join(
                f"{s}: {client.call('control.' + args.command, {'session': s})}" for s in args.sessions
            )
        if args.command == "close-project":
            return "\n".join(
                f"{p}: {client.call('control.close_project', {'project': p})}" for p in args.projects
            )
        if args.command == "stop":
            return "\n".join(stop(client, s) for s in args.sessions)
        if args.command == "restart":
            return str(client.call("control.restart", {"even_if_working": args.even_if_working}))
        params = json.loads(args.params) if args.params else None
        return json.dumps(client.call(args.method, params), indent=2)
    finally:
        client.close()


def main() -> int:
    try:
        print(run(sys.argv[1:]))
    except Refused as e:
        print(f"ovra: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
