"""Tests for prune_target.py: python3 -B -m unittest discover -s scripts"""

import contextlib
import io
import os
import pathlib
import sys
import tempfile
import time
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import prune_target  # noqa: E402

NOW = 2_000_000_000
OLD = NOW - 30 * prune_target.DAY
RECENT = NOW - prune_target.DAY


class Prune(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.target = pathlib.Path(tmp.name)

    def put(self, rel, used, size=10):
        path = self.target / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x" * size)
        os.utime(path, (used, used))
        return path

    def test_removes_units_unused_for_a_week_and_keeps_the_rest(self):
        self.put("debug/build/ovra-core/0123456789abcdef/fingerprint/lib", OLD, 100)
        self.put("debug/build/ovra-core/fedcba9876543210/fingerprint/lib", RECENT)
        self.put("debug/incremental/ovra_core-1a2b/s-1/dep-graph.bin", OLD, 50)
        self.put("debug/.fingerprint/serde-1a2b/lib", OLD, 5)
        self.put("x86_64-unknown-linux-gnu/release/build/libc-3c4d/out/a", OLD, 7)
        self.put("debug/ovra-daemon", OLD)
        self.put("dev-data/store.db", OLD)

        freed = prune_target.prune(self.target, NOW)

        self.assertEqual(freed, 162)
        left = sorted(str(p.relative_to(self.target)) for p in self.target.rglob("*") if p.is_file())
        self.assertEqual(
            left,
            ["debug/build/ovra-core/fedcba9876543210/fingerprint/lib", "debug/ovra-daemon", "dev-data/store.db"],
        )

    def test_a_unit_read_lately_counts_as_used(self):
        lib = self.put("debug/build/serde/0123456789abcdef/fingerprint/lib", OLD)
        os.utime(lib, (RECENT, OLD))

        prune_target.prune(self.target, NOW)

        self.assertTrue(lib.exists())

    def test_old_layout_build_script_folders_are_units(self):
        self.put("debug/build/libc-0a1b/out/a", OLD)
        kept = self.put("debug/build/serde-2c3d/out/a", RECENT)

        prune_target.prune(self.target, NOW)

        self.assertFalse((self.target / "debug/build/libc-0a1b").exists())
        self.assertTrue(kept.exists())

    def test_runs_once_a_day(self):
        stale = self.put("debug/build/libc-0a1b/out/a", time.time() - 30 * prune_target.DAY)
        (self.target / prune_target.STAMP).touch()
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": str(self.target)}):
            prune_target.main([])
            self.assertTrue(stale.exists())
            with contextlib.redirect_stdout(io.StringIO()):
                prune_target.main(["--now"])
        self.assertFalse(stale.exists())
        self.assertGreater((self.target / prune_target.STAMP).stat().st_mtime, time.time() - 60)


if __name__ == "__main__":
    unittest.main()
