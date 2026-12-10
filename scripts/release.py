#!/usr/bin/env python3
"""The release job's checks and update feeds (docs/specs/updates.md, ADR 0043).

  release.py check <tag>
      Checks that the tag names app/tauri.conf.json's and Cargo.toml's
      version, that
      docs/releases/<version>.md holds the notes and that app/updater.pub
      holds the key; prints `version=` and `channel=` lines for
      $GITHUB_OUTPUT.
  release.py feed <version> <assets dir> <notes file> <out file>
      Writes a channel's feed for the signed updater artifacts in the
      folder, pointing at the version's own release.
  release.py newer <version> <feed file>
      Exits 0 when <version> is newer than the feed's (or there is no
      feed), else 1: a Stable release also rewrites Beta's feed then.
"""

from __future__ import annotations

import datetime
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/shelenhovskyi/ovra"
TAG = re.compile(r"^v(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?$")

# Updater artifact suffix -> the feed's platforms. The macOS build is
# universal: one archive serves both.
PLATFORMS = {
    ".app.tar.gz": ["darwin-aarch64", "darwin-x86_64"],
    "-setup.exe": ["windows-x86_64"],
    ".AppImage": ["linux-x86_64"],
}


class ReleaseError(Exception):
    pass


def parse_tag(tag: str) -> tuple[str, str]:
    """`v0.3.0` -> ("0.3.0", "stable"); `v0.3.0-beta.1` -> beta."""
    m = TAG.match(tag)
    if not m:
        raise ReleaseError(f"{tag}: a release tag is v1.2.3 or v1.2.3-beta.4")
    version = tag[1:]
    return version, ("beta" if m.group(4) else "stable")


def key(version: str) -> tuple[int, int, int, int, int]:
    """Orders versions as semver does: 1.2.3-beta.4 < 1.2.3."""
    m = TAG.match("v" + version)
    if not m:
        raise ReleaseError(f"{version}: not a release version")
    major, minor, patch, beta = m.groups()
    final = 1 if beta is None else 0
    return int(major), int(minor), int(patch), final, int(beta or 0)


def check(tag: str, root: Path = ROOT) -> dict[str, str]:
    version, channel = parse_tag(tag)
    conf = json.loads((root / "app/tauri.conf.json").read_text())
    if conf.get("version") != version:
        raise ReleaseError(f"{tag}: app/tauri.conf.json says {conf.get('version')}")
    # The core says and compares the crates' version (CARGO_PKG_VERSION).
    crates = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M)
    if not crates or crates.group(1) != version:
        raise ReleaseError(f"{tag}: Cargo.toml's workspace version differs")
    notes = root / "docs/releases" / f"{version}.md"
    if not notes.is_file() or not notes.read_text().strip():
        raise ReleaseError(f"{tag}: write the notes in docs/releases/{version}.md")
    if not (root / "app/updater.pub").read_text().strip():
        raise ReleaseError("app/updater.pub is empty: the owner makes the key first")
    return {"version": version, "channel": channel, "notes": str(notes.relative_to(root))}


def feed(version: str, assets: Path, notes: str, now: datetime.datetime) -> dict:
    platforms: dict[str, dict[str, str]] = {}
    for path in sorted(assets.rglob("*")):
        for suffix, names in PLATFORMS.items():
            if not path.name.endswith(suffix):
                continue
            sig = path.with_name(path.name + ".sig")
            if not sig.is_file():
                raise ReleaseError(f"{path.name} has no signature")
            for name in names:
                if name in platforms:
                    raise ReleaseError(f"two artifacts for {name}")
                platforms[name] = {
                    "signature": sig.read_text().strip(),
                    "url": f"{REPO}/releases/download/v{version}/{path.name}",
                }
    missing = {n for names in PLATFORMS.values() for n in names} - platforms.keys()
    if missing:
        raise ReleaseError(f"no artifact for {', '.join(sorted(missing))}")
    return {
        "version": version,
        "notes": notes,
        "pub_date": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }


def newer(version: str, feed_file: Path) -> bool:
    if not feed_file.is_file():
        return True
    return key(version) > key(json.loads(feed_file.read_text())["version"])


def main(args: list[str]) -> int:
    try:
        match args:
            case ["check", tag]:
                for name, value in check(tag).items():
                    print(f"{name}={value}")
            case ["feed", version, assets, notes, out]:
                made = feed(
                    version,
                    Path(assets),
                    Path(notes).read_text().strip(),
                    datetime.datetime.now(datetime.UTC),
                )
                Path(out).write_text(json.dumps(made, indent=2) + "\n")
            case ["newer", version, feed_file]:
                return 0 if newer(version, Path(feed_file)) else 1
            case _:
                print(__doc__, file=sys.stderr)
                return 2
    except ReleaseError as e:
        print(f"release: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
