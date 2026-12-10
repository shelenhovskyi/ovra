#!/usr/bin/env python3
"""Seed the fuzz corpora (fuzz/corpus/<target>/, not in git) from what the
tests already know: the Full access command corpus, and hosts and paths
the examples use. libFuzzer keeps what it finds next to them."""

import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "crates" / "core" / "src" / "policy" / "full" / "corpus"

SEEDS = {
    "hosts": [
        "example.com", "Example.COM.", "[::1]", "127.1", "0x7f.1", "2130706433",
        "*.github.com", "10.0.0.1", "::ffff:10.0.0.1", "2002:a00:1::1",
        "src/main.rs", "./a//b/.", "../x", "C:/x", "a\\b", "file:x", "GIT~1/config",
    ],
    "proxy_url": [
        "https://user:pa%40ss@Example.com:8443/x", "http://a@b@c.com/", "[::1]:80",
        "example.com:0", "https://good.com\\@evil.com/", "HTTP://[0:0::1]:65535",
    ],
}


def entries(text: str) -> list[str]:
    return [e.rstrip() for e in text.split("\n---\n")[1:]]


def main() -> None:
    SEEDS["full_access"] = [
        command
        for name in ("asks.txt", "runs.txt")
        for command in entries((CORPUS / name).read_text())
    ]
    for target, seeds in SEEDS.items():
        folder = ROOT / "fuzz" / "corpus" / target
        folder.mkdir(parents=True, exist_ok=True)
        for seed in seeds:
            data = seed.encode()
            (folder / hashlib.sha1(data).hexdigest()).write_bytes(data)


if __name__ == "__main__":
    main()
