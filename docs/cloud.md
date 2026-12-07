# Cloud sessions

How Ovra's Claude Code cloud sessions (claude.ai/code and project threads)
get a ready container, and how their builds stay warm.

## Setup script and snapshot

Project threads do not run the repository's hooks, so the SessionStart hook
(`scripts/session-start.sh`) helps only plain cloud sessions. Every session
in the `ovra` environment instead starts from the environment's setup script,
which is one line:

```sh
if [ -f ovra/scripts/cloud-env.sh ]; then (cd ovra && bash scripts/cloud-env.sh) || true; fi
```

`scripts/cloud-env.sh` runs the hook's installs (pinned tools, apt packages,
pnpm packages, crates, the toolchain), installs sccache, writes
`~/.cargo/config.toml` (no incremental caches, line tables only for debug
info, the rustc wrapper below) and then builds the Rust tests until about
240 s have passed. When the setup
script ends within about five minutes the cloud snapshots the disk and later
sessions start from it, so the tools are there and the dependencies that
finished compiling are not compiled again. The snapshot is rebuilt when the
environment's script or network settings change and after about seven days;
a change to `cloud-env.sh` itself reaches the snapshot only then.

## Shared compile cache (sccache on Cloudflare R2)

`~/.cargo/bin/ovra-rustc-wrapper` (`scripts/rustc-wrapper.sh`) runs rustc
through sccache when the session has these environment variables, and runs
rustc as is when it does not:

| Variable                                     | Value                                                        |
| -------------------------------------------- | ------------------------------------------------------------ |
| `SCCACHE_BUCKET`                             | the R2 bucket's name                                         |
| `SCCACHE_ENDPOINT`                           | `https://<account id>.r2.cloudflarestorage.com`              |
| `SCCACHE_REGION`                             | `auto` (the default)                                         |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | an R2 API token with Object Read & Write on that bucket only |

The variables are read when a session's VM starts, so a change reaches new
sessions, not running ones. A cache that cannot be reached does not fail a
build: sccache compiles locally. `sccache --show-stats` shows hits and misses.

Anyone who can start a session in the environment can read the key and write
to the cache, and every session trusts what the cache returns, so keep the
token limited to this one bucket.
