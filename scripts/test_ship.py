import pathlib
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO

import ship


def run(cwd, *args):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


class Promote(unittest.TestCase):
    """main moves by fast-forward to the newest dev commit that passed CI."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = pathlib.Path(self.tmp.name)
        self.remote = root / "remote.git"
        self.work = root / "work"
        run(root, "init", "-q", "--bare", "-b", "main", str(self.remote))
        run(root, "init", "-q", "-b", "main", str(self.work))
        for k, v in (("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")):
            run(self.work, "config", k, v)
        run(self.work, "remote", "add", "origin", str(self.remote))
        self.c0 = self.commit("c0")
        run(self.work, "push", "-q", "origin", "HEAD:main", "HEAD:dev")
        self.old_root = ship.ROOT
        ship.ROOT = self.work

    def tearDown(self):
        ship.ROOT = self.old_root
        self.tmp.cleanup()

    def commit(self, msg):
        run(self.work, "commit", "-q", "--allow-empty", "-m", msg)
        return run(self.work, "rev-parse", "HEAD")

    def main_sha(self):
        return run(self.remote, "rev-parse", "main")

    def promote(self, green):
        out = StringIO()
        with redirect_stdout(out):
            ship.promote(lambda: green)
        return out.getvalue()

    def test_main_moves_to_the_newest_green_dev_commit_not_past_it(self):
        c1, c2 = self.commit("c1"), self.commit("c2")
        run(self.work, "push", "-q", "origin", "HEAD:dev")
        self.promote([c1, self.c0])
        self.assertEqual(self.main_sha(), c1)
        self.assertNotEqual(self.main_sha(), c2)

    def test_nothing_green_ahead_leaves_main(self):
        self.commit("c1")
        run(self.work, "push", "-q", "origin", "HEAD:dev")
        self.assertIn("already holds", self.promote([self.c0]))
        self.assertEqual(self.main_sha(), self.c0)

    def test_main_never_moves_backwards_or_sideways(self):
        run(self.work, "checkout", "-q", "-b", "side", self.c0)
        on_main = self.commit("straight to main")
        run(self.work, "push", "-q", "origin", "HEAD:main")
        run(self.work, "checkout", "-q", "-B", "d", self.c0)
        on_dev = self.commit("dev only")
        run(self.work, "push", "-q", "origin", "HEAD:dev")
        self.assertIn("lacks", self.promote([on_dev]))
        self.assertEqual(self.main_sha(), on_main)


if __name__ == "__main__":
    unittest.main()
