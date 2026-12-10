"""Tests for release.py: python3 -B -m unittest discover -s scripts"""

import datetime
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import release  # noqa: E402

NOW = datetime.datetime(2026, 12, 10, 12, 0, tzinfo=datetime.UTC)


class Release(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = pathlib.Path(tmp.name)

    def put(self, rel, text):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def test_tags_name_a_channel(self):
        self.assertEqual(release.parse_tag("v0.3.0"), ("0.3.0", "stable"))
        self.assertEqual(release.parse_tag("v0.3.0-beta.2"), ("0.3.0-beta.2", "beta"))
        for bad in ["0.3.0", "v0.3", "v0.3.0-rc.1", "v0.3.0-beta"]:
            with self.assertRaises(release.ReleaseError):
                release.parse_tag(bad)

    def test_a_beta_comes_before_its_stable(self):
        order = ["0.2.9", "0.3.0-beta.1", "0.3.0-beta.10", "0.3.0", "0.10.0-beta.1"]
        self.assertEqual(sorted(reversed(order), key=release.key), order)

    def test_check_wants_the_version_the_notes_and_the_key(self):
        self.put("app/tauri.conf.json", json.dumps({"version": "0.3.0"}))
        self.put("Cargo.toml", '[workspace.package]\nversion = "0.2.0"\n')
        self.put("app/updater.pub", "")
        with self.assertRaisesRegex(release.ReleaseError, "app/tauri.conf.json says 0.3.0"):
            release.check("v0.4.0", self.root)
        with self.assertRaisesRegex(release.ReleaseError, "Cargo.toml"):
            release.check("v0.3.0", self.root)
        self.put("Cargo.toml", '[workspace.package]\nversion = "0.3.0"\n')
        with self.assertRaisesRegex(release.ReleaseError, "docs/releases/0.3.0.md"):
            release.check("v0.3.0", self.root)
        self.put("docs/releases/0.3.0.md", "- Faster\n")
        with self.assertRaisesRegex(release.ReleaseError, "updater.pub"):
            release.check("v0.3.0", self.root)
        self.put("app/updater.pub", "KEY\n")
        self.assertEqual(
            release.check("v0.3.0", self.root),
            {"version": "0.3.0", "channel": "stable", "notes": "docs/releases/0.3.0.md"},
        )

    def test_the_feed_points_each_platform_at_its_signed_artifact(self):
        for name in ["mac/Ovra.app.tar.gz", "win/Ovra_0.3.0_x64-setup.exe", "linux/ovra_0.3.0_amd64.AppImage"]:
            self.put(name, "bytes")
            self.put(name + ".sig", f"SIG {name}\n")
        self.put("mac/Ovra_0.3.0_universal.dmg", "first install only")
        made = release.feed("0.3.0", self.root, "- Faster", NOW)
        self.assertEqual(made["pub_date"], "2026-12-10T12:00:00Z")
        self.assertEqual(
            sorted(made["platforms"]), ["darwin-aarch64", "darwin-x86_64", "linux-x86_64", "windows-x86_64"]
        )
        self.assertEqual(
            made["platforms"]["windows-x86_64"],
            {
                "signature": "SIG win/Ovra_0.3.0_x64-setup.exe",
                "url": "https://github.com/shelenhovskyi/ovra/releases/download/v0.3.0/Ovra_0.3.0_x64-setup.exe",
            },
        )

    def test_the_feed_refuses_an_unsigned_or_missing_artifact(self):
        self.put("mac/Ovra.app.tar.gz", "bytes")
        with self.assertRaisesRegex(release.ReleaseError, "no signature"):
            release.feed("0.3.0", self.root, "", NOW)
        self.put("mac/Ovra.app.tar.gz.sig", "SIG")
        with self.assertRaisesRegex(release.ReleaseError, "linux-x86_64, windows-x86_64"):
            release.feed("0.3.0", self.root, "", NOW)

    def test_a_stable_release_moves_beta_only_forward(self):
        beta = self.root / "beta.json"
        self.assertTrue(release.newer("0.3.0", beta))
        beta.write_text(json.dumps({"version": "0.3.0-beta.2"}))
        self.assertTrue(release.newer("0.3.0", beta))
        beta.write_text(json.dumps({"version": "0.4.0-beta.1"}))
        self.assertFalse(release.newer("0.3.0", beta))


if __name__ == "__main__":
    unittest.main()
