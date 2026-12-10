#!/usr/bin/env bash
# SessionStart hook for Claude Code cloud sessions (.claude/settings.json).
# Gets a fresh Linux container ready for `just check`, `just test`,
# `just e2e` and `just lint` with no manual step. Runs only in the cloud
# (CLAUDE_CODE_REMOTE=true): on a person's own computer it does nothing.
# Idempotent; a repeat start skips every install (about a second).
set -euo pipefail

[ "${CLAUDE_CODE_REMOTE:-}" = "true" ] || exit 0
[ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] || exit 0

cd "${CLAUDE_PROJECT_DIR:-$(dirname "$0")/..}"
started=$(date +%s)
say() { echo "session-start: $*" >&2; }

# --- Rust tools: pinned musl binaries, checked against their SHA-256. -------
# cargo-deny must be 0.19 or newer: 0.18 rejects deny.toml.
bin="$HOME/.cargo/bin"
mkdir -p "$bin"
tool() { # name version url sha256 path-in-archive
  local name=$1 version=$2 url=$3 sum=$4 inner=$5
  if "$bin/$name" --version 2>/dev/null | grep -qF "$version"; then return; fi
  local tmp
  tmp=$(mktemp -d)
  curl -fsSL --retry 3 -o "$tmp/a.tgz" "$url"
  echo "$sum  $tmp/a.tgz" | sha256sum --check --status ||
    { say "$name: checksum mismatch"; rm -rf "$tmp"; return 1; }
  tar -xzf "$tmp/a.tgz" -C "$tmp" "$inner"
  install -m 755 "$tmp/$inner" "$bin/$name"
  rm -rf "$tmp"
  say "installed $name $version"
}
gh=https://github.com
tool just 1.59.0 \
  "$gh/casey/just/releases/download/1.59.0/just-1.59.0-x86_64-unknown-linux-musl.tar.gz" \
  409044617b6f06517c1035e55ca38c8c856ff8b650e41bc2aa1ef82d5903a23e just
tool cargo-nextest 0.9.152 \
  "$gh/nextest-rs/nextest/releases/download/cargo-nextest-0.9.152/cargo-nextest-0.9.152-x86_64-unknown-linux-musl.tar.gz" \
  521c5f790ed07ee69d0a88403d9d86a8c8ab27977f12fc73f22aa4e7e14a0f71 cargo-nextest
tool cargo-deny 0.19.2 \
  "$gh/EmbarkStudios/cargo-deny/releases/download/0.19.2/cargo-deny-0.19.2-x86_64-unknown-linux-musl.tar.gz" \
  0c722daba6e38497a008c75f9232578481f0a1ad621d99865024a68204f18cc7 \
  cargo-deny-0.19.2-x86_64-unknown-linux-musl/cargo-deny
tool cargo-machete 0.9.1 \
  "$gh/bnjbvr/cargo-machete/releases/download/v0.9.1/cargo-machete-v0.9.1-x86_64-unknown-linux-musl.tar.gz" \
  640b0814480b401e4e72201e52a13e1311b8eb8d7c27faa08bbe9886f252f26d \
  cargo-machete-v0.9.1-x86_64-unknown-linux-musl/cargo-machete

# --- System packages: only the missing ones. ---------------------------------
# webkit/gtk for `cargo clippy -p ovra-app` (just lint), bubblewrap for the
# Linux sandbox, mingw-w64 for the gate's Windows build check.
missing=()
for p in pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
  libayatana-appindicator3-dev bubblewrap gcc-mingw-w64-x86-64; do
  dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p")
done
if [ ${#missing[@]} -gt 0 ] && command -v apt-get >/dev/null; then
  sudo=""
  [ "$(id -u)" -eq 0 ] || sudo="sudo"
  $sudo apt-get update -q >/dev/null
  DEBIAN_FRONTEND=noninteractive $sudo apt-get install -y -q --no-install-recommends \
    "${missing[@]}" >/dev/null
  say "installed ${missing[*]}"
fi

# --- Rust target for the gate's Windows build check (`cargo check` only). ---
if ! rustup target list --installed | grep -qx x86_64-pc-windows-gnu; then
  rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1 && say "added the Windows target"
fi

# --- JavaScript packages: again only when a manifest or the lockfile changed.
hashes=node_modules/.session-start.sha256
manifests() { git ls-files 'package.json' '*/package.json' pnpm-lock.yaml pnpm-workspace.yaml; }
if ! sha256sum --check --status "$hashes" 2>/dev/null; then
  rm -f "$hashes"
  pnpm install --frozen-lockfile --reporter=silent
  manifests | xargs sha256sum >"$hashes"
  say "pnpm install done"
fi

# --- Rust crates: fetch once per Cargo.lock. ---------------------------------
fetched="$HOME/.cargo/.ovra-fetch.sha256"
if ! sha256sum --check --status "$fetched" 2>/dev/null; then
  rm -f "$fetched"
  cargo fetch --locked --quiet
  sha256sum "$PWD/Cargo.lock" "$PWD/rust-toolchain.toml" >"$fetched"
  say "cargo fetch done"
fi

# --- Session environment. ----------------------------------------------------
# One target dir for the checkout and any git worktree made from it, so a
# worktree does not build the whole workspace again; no incremental caches,
# which cost disk and give nothing to one-off builds.
common=$(git rev-parse --path-format=absolute --git-common-dir)
target="$(dirname "$common")/target"
if [ -n "${CLAUDE_ENV_FILE:-}" ]; then
  {
    echo "export CARGO_INCREMENTAL=0"
    echo "export CARGO_TARGET_DIR=\"$target\""
  } >>"$CLAUDE_ENV_FILE"
fi

# --- Disk: the target dir grows with every build. ----------------------------
limit_gb=40
if [ -d "$target" ]; then
  used_gb=$(($(du -s --block-size=1G "$target" | cut -f1)))
  if [ "$used_gb" -ge "$limit_gb" ]; then
    say "target is ${used_gb} GB (limit ${limit_gb} GB): cargo clean"
    CARGO_TARGET_DIR="$target" cargo clean --quiet
  elif [ "$used_gb" -ge $((limit_gb * 3 / 4)) ]; then
    say "target is ${used_gb} GB; it is cleaned at ${limit_gb} GB"
  fi
fi

say "ready in $(($(date +%s) - started)) s"
