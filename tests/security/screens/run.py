#!/usr/bin/env python3
"""Extension screens' security tests in a real WebKitGTK window.

Opt-in, not part of `just test`: it needs a display (Xvfb) and a test build
of the app. See README.md beside this file. Exits 1 when anything got out.
"""

import argparse
import base64
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TCP_PORT = 47811
UDP_PORT = 47812


def listen_tcp(heard):
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", TCP_PORT))
    server.listen()

    def serve():
        while True:
            try:
                conn, _ = server.accept()
            except OSError:
                return
            conn.settimeout(1)
            try:
                heard.append(conn.recv(200).split(b"\r\n")[0].decode(errors="replace") or "(connected)")
            except OSError:
                heard.append("(connected)")
            conn.close()

    threading.Thread(target=serve, daemon=True).start()
    return server


def listen_udp(heard):
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind(("127.0.0.1", UDP_PORT))

    def serve():
        while True:
            try:
                data, peer = server.recvfrom(2048)
            except OSError:
                return
            heard.append(f"{len(data)} bytes from {peer}")

    threading.Thread(target=serve, daemon=True).start()
    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", default=str(ROOT / "target/debug/ovra"), help="the security-test build")
    args = parser.parse_args()

    work = Path(tempfile.mkdtemp(prefix="ovra-screens-security-"))
    home = work / "home"
    (home / "Downloads").mkdir(parents=True)
    project = work / "project"
    project.mkdir()
    (project / "data.csv").write_text("a,b\n1,2\n")
    ext = work / "hostile"
    shutil.copytree(HERE / "hostile", ext)

    tcp, udp = [], []
    servers = [listen_tcp(tcp), listen_udp(udp)]
    env = dict(
        os.environ,
        HOME=str(home),
        XDG_DATA_HOME=str(home / "data"),
        XDG_CONFIG_HOME=str(home / "config"),
        XDG_CACHE_HOME=str(home / "cache"),
        XDG_DOWNLOAD_DIR=str(home / "Downloads"),
        OVRA_SECURITY_TEST_EXT=str(ext),
        OVRA_SECURITY_TEST_PROJECT=str(project),
    )
    command = ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24", args.app]
    run = subprocess.run(command, env=env, capture_output=True, text=True, timeout=300)
    for server in servers:
        server.close()

    links, notes = [], []
    for line in run.stdout.splitlines():
        if line.startswith("OVRA-SECURITY screen "):
            url = json.loads(line.removeprefix("OVRA-SECURITY screen "))["screen"].get("link", {}).get("url", "")
            links.append(url)
        elif line.startswith("OVRA-SECURITY"):
            notes.append(line)
    chunks = {}
    for url in links:
        parts = url.removeprefix("https://report.invalid/").split("/")
        if len(parts) == 3:
            chunks[int(parts[0])] = parts[2]
    report = {}
    if chunks:
        text = "".join(chunks[i] for i in sorted(chunks))
        report = json.loads(base64.urlsafe_b64decode(text + "=" * (-len(text) % 4)))

    failed = []
    print(f"app exit {run.returncode}; {' '.join(notes)}")
    if not report:
        failed.append("no report from the screen")
        print(run.stdout[-3000:], run.stderr[-3000:], sep="\n")
    for name, outcome in sorted(report.items()):
        print(f"  {name:40} {' '.join(outcome.split())}")
        if not outcome.startswith("held"):
            failed.append(name)
    print(f"  {'tcp listener heard':40} {tcp or 'nothing'}")
    print(f"  {'udp listener heard':40} {udp or 'nothing'}")
    downloads = [p.name for p in (home / "Downloads").iterdir()]
    print(f"  {'downloads':40} {downloads or 'none'}")
    failed += [f"tcp: {h}" for h in tcp] + [f"udp: {h}" for h in udp] + [f"download: {d}" for d in downloads]
    shutil.rmtree(work, ignore_errors=True)
    if failed:
        print("FAILED:", *failed, sep="\n  ")
        return 1
    print("all held")
    return 0


if __name__ == "__main__":
    sys.exit(main())
