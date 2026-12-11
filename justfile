# Single entry point for humans and agents. `just --list` shows everything.

set windows-shell := ["pwsh", "-NoLogo", "-Command"]

default:
    @just --list

# Fast checks, about a minute: formatting, clippy, repo rules, UI types.
check: clean-old
    cargo fmt --all --check
    cargo clippy --workspace --exclude ovra-app --all-targets --all-features -- -D warnings
    scripts/check-english.sh
    python3 scripts/check_crate_graph.py
    python3 scripts/check_case_names.py
    python3 scripts/check_spacing.py
    python3 scripts/check_hover_steady.py
    python3 scripts/check_focus_regions.py
    python3 scripts/check_first_script.py
    python3 scripts/check_drag.py
    python3 scripts/check_markup_escapes.py
    python3 scripts/check_test_waits.py
    python3 scripts/check_vi_mock.py
    python3 scripts/check_test_marks.py
    python3 scripts/check_docs.py
    node tests/agents/flows/routes.ts --self-check
    pnpm exec biome check .
    pnpm --filter @ovra/ui check

# Rust and UI unit tests.
test: clean-old
    cargo nextest run --workspace --all-features --no-tests=pass
    cargo test --workspace --exclude ovra-app --all-features --doc
    pnpm --filter @ovra/ui test
    python3 scripts/check_test_budgets.py rust ui
    python3 -B -m unittest discover -s scripts

# Remove Rust build output unused for a week (`check` and `test` do it daily).
clean-old *args:
    python3 scripts/prune_target.py {{args}}

# Build the UI and the headless daemon.
build-headless:
    pnpm --filter @ovra/ui build
    # One build, so ovra-core and its dependents compile once for all three
    # (separate builds asked for different features and rebuilt them).
    cargo build -p ovra-daemon -p ovra-agent-runtime -p ovra-lsp --features ovra-daemon/fake-agent,ovra-agent-runtime/fake-claude,ovra-lsp/fake-server --bin ovra-daemon --bin fake-claude --bin fake-lsp

# The check before a push: only the checks and tests the change can reach
# (scripts/gate.py). `just gate --plan` prints what would run. The full suite
# runs in CI on each batch of pushes.
gate *args:
    python3 scripts/gate.py {{args}}

# Land the current branch: rebase on dev, `just gate`, push to dev, then
# move main to the newest dev commit that passed CI (scripts/ship.py).
ship *args:
    python3 scripts/ship.py {{args}}

# End-to-end UI tests against headless mode, on parallel workers. Their summed
# time depends on the machine, so past its budget this only warns. Tests
# tagged @extra (timing-dependent) are left out: `just e2e-extra` runs them.
e2e: build-headless
    pnpm --filter @ovra/e2e test --grep-invert @extra
    python3 scripts/check_test_budgets.py e2e-parallel

# The UI test budget: each test's median CPU time over three runs, as one
# run's sum moves by a tenth on the same code. Run it in test-speed work and
# when adding many UI tests; `just test` only warns.
ui-budget:
    for n in 1 2 3; do pnpm --filter @ovra/ui test && cp ui/test-results/vitest.json ui/test-results/vitest-$n.json || exit 1; done
    python3 scripts/check_test_budgets.py ui-budget

# The e2e time budget, on one worker so tests do not slow each other down
# (~110 s). Run it in test-speed work and when adding many e2e tests.
e2e-budget: build-headless
    pnpm --filter @ovra/e2e test --workers 1 --grep-invert @extra
    python3 scripts/check_test_budgets.py e2e

# The e2e suite in WebKit, the engine of the macOS app's window (Chromium is
# the default). CI runs it on each batch of pushes; run it when a change
# touches scrolling, selection, keys, the clipboard or animations. Needs
# `pnpm --filter @ovra/e2e exec playwright install --with-deps webkit` once.
e2e-webkit: build-headless
    OVRA_E2E_BROWSER=webkit pnpm --filter @ovra/e2e test --grep-invert @extra
    python3 scripts/check_test_budgets.py e2e-webkit

# Optional e2e tests (tagged @extra): timing-dependent checks, such as
# scrolling while text streams in. Run them when you change that behaviour;
# CI runs them without failing the build.
e2e-extra: build-headless
    pnpm --filter @ovra/e2e test --grep @extra

# The journeys (tagged @journey): the few flows that must never break,
# listed in docs/testing.md.
e2e-journeys: build-headless
    pnpm --filter @ovra/e2e test --grep @journey

# Phase 1 speed gate: release daemon against a generated 100k-file repository.
# Separate from `just test` / `just e2e`; CI runs it in its own job.
perf:
    pnpm --filter @ovra/ui build
    cargo build --release -p ovra-daemon
    cargo build --release -p ovra-worktree --example bench
    pnpm --filter @ovra/perf test

# The soak: rounds of fake agent sessions against the headless build, then
# the window and the core at rest (memory per session, growth per round,
# frames, page changes, CPU). Targets: soak.* in tests/perf/targets.json.
# Outside the gate and CI; run it after a change to sessions or the list.
soak: build-headless
    pnpm --filter @ovra/perf exec playwright test -c soak.config.ts

# Live agent suite: the real, signed-in `claude` through headless mode
# (tests/agents/README.md). Opt-in: it uses the plan's limits and takes minutes.
# `just agents-live record` also rewrites crates/agent-runtime/fixtures.
agents-live mode="check": build-headless
    OVRA_UPDATE_FIXTURES={{ if mode == "record" { "1" } else { "0" } }} pnpm --filter @ovra/agents-live test

# Fuzz one target of fuzz/ for `seconds` (full_access, hosts, proxy_url).
# Needs nightly Rust and cargo-fuzz; outside `just gate` and the budgets.
# A crash is saved in fuzz/artifacts/<target>/; rerun it with
# `cargo +nightly fuzz run <target> <file>` in fuzz/.
fuzz target seconds="60":
    python3 scripts/fuzz_seeds.py
    # The workspace's versions: cargo adds libfuzzer-sys and drops the rest.
    cp Cargo.lock fuzz/Cargo.lock
    cd fuzz && cargo +nightly fuzz run {{target}} -- -max_total_time={{seconds}} -max_len=512 -timeout=5

# Real flows: sample projects (an iOS-like app, its backend, docs, a
# Redmine-like CLI) driven through the UI by a scripted person, with the real
# `claude` and an API key in OVRA_TEST_API_KEY. Opt-in, minutes and dollars;
# writes what happened to target/flows/ (tests/agents/flows/README.md).
flows *args: build-headless
    node tests/agents/flows/run.ts {{args}}

# Typical asks against the Coordinator's role prompt: answer, task or a
# question back (agents/evals/routes.jsonl), graded by what each came to.
# Run after each role prompt change; `--runs 5` gives pass rates with 95%
# intervals to compare prompts by. Needs OVRA_TEST_API_KEY or
# `--own-login`. Opt-in, minutes and tokens; `just check` only runs the
# graders' own check (`--self-check`).
routes *args: build-headless
    node tests/agents/flows/routes.ts {{args}}

# The agent browser against a real Chromium, without the sandbox (opt-in).
# `path` is the browser; empty finds it on PATH.
browser-live path="":
    OVRA_BROWSER_LIVE="{{path}}" cargo test -p ovra-browser --test live -- --ignored --nocapture

# Everything CI lints.
lint: check
    cargo clippy -p ovra-app --all-targets -- -D warnings
    cargo deny check
    cargo machete
    pnpm exec knip

# Core + UI in a regular browser: open the printed OVRA_URL.
dev-headless: build-headless
    cargo run -p ovra-daemon -- --port 7777

# Drive the Ovra app running on this computer without pressing on its window:
# `just ctl status`, `archive`, `close-project`, `stop`, `restart`
# (docs/specs/control-socket.md). For maintenance agents of the person.
ctl *args:
    python3 scripts/ovra_ctl.py {{args}}

# Desktop app with hot reload (needs a display).
dev:
    pnpm exec tauri dev

# Desktop app build without installers.
build-app:
    pnpm exec tauri build --no-bundle

# Ovra's Linux builds that the app installs on remote machines (ADR 0016),
# for a development build of the app: build them, then build the app with
# OVRA_REMOTE_DAEMON_DIR set to the folder this prints. Needs the two musl
# targets (rustup target add x86_64-unknown-linux-musl
# aarch64-unknown-linux-musl) and a linker for each.
remote-daemon:
    #!/usr/bin/env sh
    set -eu
    out="$PWD/target/remote-daemon"
    mkdir -p "$out"
    for arch in x86_64 aarch64; do
      target="$arch-unknown-linux-musl"
      cargo build --release -p ovra-daemon --target "$target"
      cp "target/$target/release/ovra-daemon" "$out/ovra-daemon-$target"
    done
    echo "OVRA_REMOTE_DAEMON_DIR=$out"

# Format everything.
fmt:
    cargo fmt --all
    pnpm exec biome format --write .

# UX review: run a persona script against headless mode (docs/ux-reviews/README.md).
ux script *args: build-headless
    node tests/e2e/ux/run.ts {{script}} {{args}}

# Project site (site/): build it into site/dist. Not part of `just test`.
site:
    pnpm --filter @ovra/site build

# Retake the site's screenshots from headless mode.
site-screenshots: build-headless
    node tests/e2e/ux/run.ts site/screenshots.ts --out target/ux/site-screenshots
