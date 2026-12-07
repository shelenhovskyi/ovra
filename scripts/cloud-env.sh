#!/usr/bin/env bash
# Setup script of the "ovra" cloud environment (Claude Code on the web). The
# environment's own script only calls this one from the parent folder:
#   if [ -f ovra/scripts/cloud-env.sh ]; then (cd ovra && bash scripts/cloud-env.sh) || true; fi
# Runs as root after the clone, before Claude starts. When it ends within
# about five minutes the whole disk is snapshotted and later sessions start
# from that snapshot (kept about seven days), so anything slow belongs here,
# not in the SessionStart hook: project threads do not run repository hooks.
#
# 1. Everything the hook installs (tools, apt, pnpm, crates), via the hook.
# 2. sccache and a rustc wrapper that uses it only when a session has the
#    cache set up (SCCACHE_BUCKET); without it builds run as before.
# 3. Cargo settings for every session: no incremental caches, and line
#    tables only for debug info (backtraces keep file and line; the test
#    build's target dir is 7 GB instead of 17 and Ovra's crates rebuild in
#    about 330 s instead of 430).
# 4. As much of the test build as fits before the deadline.
set -uo pipefail

[ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] || exit 0
cd "$(dirname "$0")/.."
started=$(date +%s)
deadline=${OVRA_SETUP_SECONDS:-240} # the snapshot is lost past ~300 s
say() { echo "cloud-env: $* ($(($(date +%s) - started)) s)" >&2; }
export PATH="$HOME/.cargo/bin:$PATH"

CLAUDE_CODE_REMOTE=true scripts/session-start.sh || say "session-start failed"

bin="$HOME/.cargo/bin"
v=0.21.0
if ! "$bin/sccache" --version 2>/dev/null | grep -qF "$v"; then
  tmp=$(mktemp -d)
  name="sccache-v$v-x86_64-unknown-linux-musl"
  curl -fsSL --retry 3 -o "$tmp/a.tgz" \
    "https://github.com/mozilla/sccache/releases/download/v$v/$name.tar.gz" &&
    echo "178e37c0b0d48f8f95f72b6ea9e1f2c1327be93822dc98de36d25c851dc65c80  $tmp/a.tgz" |
    sha256sum --check --status &&
    tar -xzf "$tmp/a.tgz" -C "$tmp" "$name/sccache" &&
    install -m 755 "$tmp/$name/sccache" "$bin/sccache" &&
    say "installed sccache $v" || say "sccache not installed"
  rm -rf "$tmp"
fi
install -m 755 scripts/rustc-wrapper.sh "$bin/ovra-rustc-wrapper"

mkdir -p "$HOME/.cargo"
cat >"$HOME/.cargo/config.toml" <<EOF
# Written by ovra/scripts/cloud-env.sh for cloud sessions.
[build]
incremental = false
rustc-wrapper = "$bin/ovra-rustc-wrapper"

[profile.dev]
debug = "line-tables-only"
EOF

# Test build: deps come first in the build order, so whatever finishes is
# kept and later sessions build only the rest. Cargo keeps every unit it
# completed when it is stopped.
left=$((deadline - ($(date +%s) - started)))
if [ "$left" -gt 20 ]; then
  timeout --signal=INT "$left" cargo nextest run --workspace --all-features --no-run \
    --cargo-quiet >/dev/null 2>&1
  say "test build: exit $? (124 = stopped at the deadline)"
fi
say "done"
exit 0
