import json
import socket
import tempfile
import threading
import unittest
from pathlib import Path

import ovra_ctl

PROJECTS = [
    {"id": "p1", "name": "ovra", "root": "/src/ovra"},
    {"id": "p2", "name": "site", "root": "/src/site"},
]
SESSIONS = [
    {"id": "s1", "title": "Fix the button", "status": {"state": "working"}},
    {"id": "s2", "title": "Tests", "status": {"state": "idle"}},
    {"id": "s3", "title": "Old", "status": {"state": "idle"}},
]
TASKS = [{"id": "t1", "coordinator": "s1", "workers": [{"session": "s2"}]}]


class FakeApp:
    """A control socket that answers as the app would, and keeps what it was asked."""

    def __init__(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = Path(self.dir.name) / "control.sock"
        self.server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.server.bind(str(self.path))
        self.server.listen(1)
        self.asked = []
        threading.Thread(target=self.serve, daemon=True).start()

    def answer(self, method, params):
        data = {
            "projects.list": PROJECTS,
            "projects.shown": {"projects": ["p1"], "hidden": ["s3"]},
            "agents.list": SESSIONS if params and params.get("project") == "p1" else [],
            "orchestration.list": TASKS if params and params.get("project") == "p1" else [],
        }
        if method.startswith("control."):
            if method == "control.restart" and not params.get("even_if_working"):
                return {"error": {"code": "conflict", "message": "2 agents are working."}}
            return {"result": "done"}
        if method in data:
            return {"result": {"type": method, "data": data[method]}}
        if method.endswith(".stop"):
            return {"result": {"type": "ok"}}
        return {"error": {"code": "forbidden", "message": f"{method} is not allowed"}}

    def serve(self):
        while True:
            try:
                conn, _ = self.server.accept()
            except OSError:
                return
            self.serve_one(conn)

    def serve_one(self, conn):
        with conn, conn.makefile("rb") as lines:
            for line in lines:
                frame = json.loads(line)
                self.asked.append((frame["method"], frame.get("params")))
                reply = {"id": frame["id"], **self.answer(frame["method"], frame.get("params"))}
                conn.sendall((json.dumps(reply) + "\n").encode())

    def run(self, *argv):
        return ovra_ctl.run(list(argv), client_for=lambda: ovra_ctl.Client(self.path, timeout=2))

    def close(self):
        self.server.close()
        self.dir.cleanup()


class OvraCtlTest(unittest.TestCase):
    def setUp(self):
        self.app = FakeApp()
        self.addCleanup(self.app.close)

    def test_status_shows_open_projects_with_parts_under_their_task(self):
        self.assertEqual(
            self.app.run("status"),
            "p1  ovra  /src/ovra\n"
            "  s1  working  Fix the button  [task t1]\n"
            "    s2  idle  Tests\n"
            "  s3  idle  Old  [archived]",
        )

    def test_stop_by_a_lead_stops_its_task(self):
        self.assertEqual(self.app.run("stop", "s1", "s2"), "stopped task t1\nstopped s2")
        self.assertIn(("orchestration.stop", {"task": "t1"}), self.app.asked)
        self.assertIn(("agents.stop", {"session": "s2"}), self.app.asked)

    def test_a_refusal_is_said(self):
        with self.assertRaisesRegex(ovra_ctl.Refused, "2 agents are working"):
            self.app.run("restart")

    def test_archive_and_raw_call(self):
        self.assertEqual(self.app.run("archive", "s3"), "s3: done")
        with self.assertRaisesRegex(ovra_ctl.Refused, "not allowed"):
            self.app.run("call", "agents.send", '{"session": "s1", "text": "hi"}')


class DataDirTest(unittest.TestCase):
    def test_where_the_app_keeps_its_data(self):
        home = {"HOME": "/Users/me"}
        self.assertEqual(
            ovra_ctl.data_dir(home, "darwin"),
            Path("/Users/me/Library/Application Support/dev.ovra.app"),
        )
        self.assertEqual(ovra_ctl.data_dir(home, "linux"), Path("/Users/me/.local/share/dev.ovra.app"))
        self.assertEqual(ovra_ctl.data_dir({**home, "OVRA_DATA_DIR": "/d"}, "linux"), Path("/d"))

    def test_nothing_running_is_said_plainly(self):
        with self.assertRaisesRegex(ovra_ctl.Refused, "not running"):
            ovra_ctl.Client(Path(tempfile.gettempdir()) / "no-such-ovra.sock")


if __name__ == "__main__":
    unittest.main()
