# Ovra

Ovra is a lightweight, agent-first IDE: a Rust core, a thin Tauri 2 shell and a
Svelte 5 UI. People set tasks and approve results; agents do the work.
Read `docs/architecture.md` (one page) and `docs/glossary.md` before changing
code, and the ADRs in `docs/adr/` that touch the area you change.

## Main goal

The person sets the task; agents do the rest (`docs/vision.md`). An agent
asks only what it cannot decide itself (the goal, an irreversible step, a
permission, something only the person's hands can do). Parts of a task
never talk to the person: they ask the task's coordinator, which answers,
decides, retries and merges, and asks the person one gathered question
only when it must. Agents never hand the person a command, prompt or click
they could do themselves. **Every place where the person must do something
by hand is a bug**: fix it, or make it one press where they already look.
Walk each feature you build as the person and justify each step left to
them.

Always write repository content in English, even when the user writes in
another language. The UI is English only: no translations, locale files or
i18n layer until the owner asks for one. CI fails on Cyrillic anywhere in the
repository. Keyboard shortcuts must still work on non-Latin layouts (match on
`KeyboardEvent.code`, not `key`); that is not localization.

## Commands

Use `just`; do not invent other commands.

- `just check` - fast checks (fmt, clippy, lints, repo rules). Run often.
- `just test` - Rust and UI unit tests.
- `just gate` - the check before a push: only what the change reaches
  (`docs/testing.md`); `just gate --plan` prints what it would run.
- `just e2e` - builds headless mode and runs Playwright against it (without
  `@extra`); `just e2e-extra` runs the optional timing-dependent specs.
- `just e2e-webkit` - the same e2e specs in WebKit, the macOS app's engine
  (CI runs it); run it when a change touches scrolling, selection, keys or
  the clipboard.
- `just e2e-budget` - the e2e time budget, on one worker (~110 s); run it in
  test-speed work and when adding many e2e tests.
- `just ui-budget` - the UI test budget, each test's median of three runs;
  run it in test-speed work and when adding many UI tests.
- `just lint` - everything CI lints, including cargo-deny and knip.
- `just fuzz <target> [seconds]` - a fuzz target of `fuzz/` (nightly Rust,
  cargo-fuzz); outside the gate and budgets.
- `just clean-old --now` - remove Rust build output unused for a week
  (`check` and `test` do it once a day).
- `just dev-headless` - core + UI in a browser, no Tauri.
- `just ctl <command>` - drive the Ovra app running on this computer (see
  "Driving the running app" below).

Land work with `just ship`: it rebases on `dev`, runs `just gate` (only what
the change reaches) and pushes to `dev`; never push to `main` yourself. CI
runs the full suite (`just test && just e2e && just lint`) and the time
budgets on each batch of pushes to `dev`, and `main` moves by fast-forward to
the newest `dev` commit that passed it (`docs/testing.md`). Run the full
suite locally only when CI is red on your change or the owner asks.

## Driving the running app

When you work on the person's computer (their terminal, Remote Control) and
need their running Ovra tidied, use `just ctl`, never screen control:
`just ctl status` (open projects, tasks with session ids, parts indented,
archived marked; `--all`, `--json`), `just ctl archive <session>...`,
`unarchive`, `close-project <project>`, `stop <session>` (a lead stops its
whole task), `restart` (after a rebuild; `--even-if-working` only when
stopping their agents is fine), `call <method> [json]`. It reaches only a
short list (`docs/specs/control-socket.md`); answering approvals, changing
access, secrets and starting agents are not on it and stay with the person. Ovra's own agents
are refused.

## Layout and boundaries

- `crates/protocol` - requests, responses and events, one module per
  domain; `ovra-core` re-exports it as `ovra_core::protocol`.
- `crates/services` - the service traits (one file per domain) with
  in-memory fakes (`src/fakes/`, `fakes` feature), path validation
  (`src/path.rs`) and protected paths; `ovra-core` re-exports it as
  `ovra_core::services` (ADR 0043).
- `crates/core` - request handling, agent sessions and permission requests
  (`src/agents/`), orchestration and review state (`src/orchestration/`),
  and the seams that name its own types (`src/services/`: agent runtimes,
  language servers, code mode, the phone companion).
  No UI, no OS APIs, no Tauri, no axum.
- `crates/fs-index` - `FsService`: listings, `.gitignore`, git status, watching.
- `crates/store` - `ProjectStore` and `SessionStore`: the project list and
  agent sessions, persisted.
- `crates/opener` - `Opener`: hands files to other applications.
- `crates/pty` - `TerminalService`: shells in pseudo-terminals.
- `crates/agent-runtime` - `AgentRuntime`: Claude sessions through the
  user's installed `claude` CLI (ADR 0006).
- `crates/acp-client` - `AgentRuntime` for agents that speak ACP, one
  generic adapter with each agent described by data (ADR 0011).
- `crates/worktree` - `Worktrees`: git worktrees, snapshots and review diffs.
- `crates/netproxy` - `NetProxy`: per-session HTTP proxies with a host
  allowlist, the sandbox's only way out.
- `crates/servers` - `DevServers`: the project's dev servers in sandbox pods,
  one per work dir (ADR 0008); `Containers`: its compose containers through
  the person's docker, read only.
- `crates/browser` - `Browser`: a sandboxed Chromium per agent session, driven
  over a CDP pipe (ADR 0009).
- `crates/forge` - `Forge`: pushes and pull requests through the user's
  installed `gh` and `git`, the only place that uses their GitHub login
  (ADR 0010; security code).
- `crates/sandbox` - `Sandbox`: the protected paths every platform shares (the
  `work_dir` list is defined in `ovra-core`, `src/protected.rs`, and
  re-exported here) and the sandbox for this OS.
- `crates/sandbox-linux` - the Linux sandbox: bubblewrap, plus a helper (the
  daemon or app itself, `helper_if_asked`) that applies Landlock and seccomp.
- `crates/sandbox-windows` - the Windows sandbox: a sandbox user and a
  write-restricted token (`docs/specs/sandbox-windows.md`, in progress).
- `crates/sandbox-macos` - the macOS sandbox: Seatbelt through
  `sandbox-exec` (`docs/specs/sandbox-macos.md`; off until the person turns
  it on, `docs/specs/sandbox-switch.md`).
- `crates/ondevice` - `OnDevice`: dictation and a small model on the
  computer itself, through a Swift helper on macOS 26
  (`docs/specs/on-device.md`).
- `crates/lsp` - `LanguageServers`: language servers found on `PATH`, run
  through the sandbox (ADR 0007); the core filters their messages.
- `crates/mcp-server` - `IdeTools`: Ovra's MCP tools for agents
  (`src/tools.json` is security code; a tool that gives agents more reach is
  a security loosening and needs the owner). Each tool has a group and
  loads on search unless marked; tokens per role are budgeted
  (`docs/specs/tool-groups.md`).
- `crates/transport` - JSON frames and the WebSocket endpoint (`ws` feature).
- `crates/daemon` - headless binary: wires services into the core, serves
  WebSocket + static UI.
- `app/` - Tauri shell: wires services, windows and IPC glue only, no logic.
- `ui/` - Svelte 5 front end. It talks to the core only through
  `ui/src/lib/transport.ts` and never knows which OS it runs on. One folder per
  area (`shell`, `tree`, `viewers`, `editor`, `palette`, `keys`); panels get the
  transport and workspace state from `useOvra()` (`ui/src/shell/context.ts`).
- Other crates, one service each (code mode, debugger, databases, tunnels,
  simulator, extensions, SSH, phone, secrets, power, resources): the crate
  map in `docs/architecture.md`.
- `tests/e2e` - Playwright against headless mode.
- `site/` - the project site on GitHub Pages (Astro): landing page, `docs/`
  rendered as pages, speed gate results from CI. `just site` builds it;
  `.github/workflows/pages.yml` deploys it. Not part of `just test`.

A new OS-facing feature is a trait in its domain's file under
`crates/services/src/`, a fake under `fakes/`, and a real implementation in its own crate wired in by `daemon`
and `app`. The core never calls the OS itself.

Allowed crate dependencies are listed in `scripts/crate-graph.json`; CI
rejects any other edge. Platform crates (`sandbox-macos`, `sandbox-windows`)
are changed only for issues labelled `platform:*`.

## Parallel work

Several agents work at once, each in its own git worktree, on one task that
owns one area (a crate, or one folder under `ui/src/`). To avoid conflicts:

- Change only the area your task owns. Need something from another area?
  Use its public API; if that API is missing, stop and say so instead of
  editing the other area.
- Shared hot spots change only in their own small task that lands first:
  root `Cargo.toml` (workspace deps and members), `scripts/crate-graph.json`,
  the protocol (`crates/protocol/src/`, `ui/src/lib/protocol/`), the
  service traits (`crates/services/src/`), the workspace state
  (`ui/src/shell/workspace.svelte.ts`), the command types
  (`ui/src/keys/commands.ts`), CI workflows.
- The protocol and the service traits grow by domain: one module per domain
  (for example `protocol/src/fs.rs`, `services/src/fs.rs`) so
  parallel tasks touch different files.
- A new crate starts as a stub (Cargo.toml, `lib.rs` with the trait, a fake,
  one test) landed on `dev` before its implementation work starts.
- A dependency used by one crate goes in that crate's `Cargo.toml` (or the
  area's entry in `ui/package.json`), not in `[workspace.dependencies]`.
  Lockfile conflicts (`Cargo.lock`, `pnpm-lock.yaml`): take `dev`'s version
  and regenerate with `cargo check` / `pnpm install`.
- `just ship` rebases on `dev` before pushing; after a clean rebase that
  left your patch the same the gate runs nothing; what `dev` brought in is
  tested by CI.
- Small changes outside your area are fine when your task needs them (a
  missing method, a new protocol field, a config line): put them in their own
  commit, ship it first, then continue.

## Acting without asking

The owner should not have to confirm routine steps. Do these yourself:

- Add a dependency named in the task plan, or any dependency under a
  permissive license (MIT, Apache-2.0, BSD, ISC, Zlib, CC0, Unlicense,
  MPL-2.0). `cargo deny check` enforces the license list.
- Make the small cross-area changes described above.
- Commit and land on `dev` (`just ship`).

Ask the owner only before:

- adding a dependency under a copyleft license (GPL, LGPL, AGPL, SSPL, ...);
- weakening security: CSP, Tauri capabilities, sandbox, netproxy, secrets,
  extension permissions, headless-mode access checks;
- deleting user data, rewriting history or force-pushing;
- changing the architecture: a new ADR or deviating from one, a new crate
  boundary, or a cross-crate, WIT or MCP API change other areas depend on.

## Claude CLI rules (ADR 0006)

- Never bundle, download or install `claude`; the user installs it and signs
  in through Claude Code's own flow. No Claude sign-in UI in Ovra.
- Never read, copy or pass on OAuth tokens or credentials
  (`~/.claude/.credentials.json`, the keychain, `CLAUDE_CODE_OAUTH_TOKEN`),
  never call Anthropic's API with them, never imitate Claude Code's headers.
  Run the binary unmodified: no `--bare`; `CLAUDE_CONFIG_DIR` only for an
  account the user added, set to that account's own folder.
- Show where usage is billed and warn when `ANTHROPIC_API_KEY` is set.
- Cap parallel agents (by default as many as the computer fits, 3 to 8;
  Settings sets a number); agents start only from a person's action,
  or from a schedule the person made and turned on (ADR 0017, opt-in); work
  a person started that a restart cut off goes on by itself.
- "Claude Code" is never part of a product, feature or panel name; plain
  facts like "Install Claude Code" are fine. No Claude or Anthropic logos.
- Keep the interactive-terminal fallback possible behind `AgentRuntime`, in
  case `claude -p` stops using subscription limits.

## Rules

- Keep `ui/src/lib/protocol/` in sync with `crates/protocol/src/`;
  method and event names are namespaced `<domain>.<name>`.
- Fix a bug at its root cause, even when that costs more time than a spot
  fix (owner, 2026-12-11). Find why the wrong state can happen at all and
  fix it where it is made (one source of truth, a structured value instead
  of re-parsed text, one rule instead of two copies); never patch only the
  place the symptom shows. Say the root cause in the commit message, and
  add a test that fails on the cause, not only on the symptom.
- Every behaviour change comes with a test; use fake agents and fake sandboxes,
  never real ones, in tests. Use `insta` snapshots for structured output.
- `pub(crate)` by default (`unreachable_pub` is on). No speculative
  abstractions, flags or dead code.
- Svelte 5 only: runes (`$state`, `$derived`, `$effect`, `$props`) and
  `onclick={...}` attributes. No `export let`, `$:`, stores for local state,
  or `on:click`.
- Minimalism first, above all in new features: a screen shows only what the
  person needs to act on now. Before adding a label, badge, count, hint, help
  line or toast, check that the screen does not already say it
  (`docs/glossary.md`, "Say each thing once") and leave it out if it does.
  Show what differs from the default, not the default; keep shortcuts in
  tooltips and Settings > Keyboard; put an explanation in a tooltip, a docs
  page or the moment it matters, not in a standing line. Word budgets in
  `tests/e2e/specs/words.spec.ts` go down freely and up only with a reason.
- Keep the public face current. A user-visible feature, rename or removal
  updates, in the same push or a `docs:` commit right after it, whatever
  of these it makes wrong: `README.md` ("How it works", "Known limits"),
  the user guide in `docs/guide/`, the site's landing page
  (`site/src/pages/index.astro`) and, when the window changes, its
  screenshots (`just site-screenshots`). No release, download or install
  promises until there is a release.
- Small changes: aim for under ~400 changed lines per commit or PR; split larger work.
- Conventional Commits. For now work lands on `dev` without PRs (`just ship`);
  when PRs are used, their sections are Summary, Assumptions, Testing.
- Add `Reviewed-by: shelenhovskyi <shelenhovskyi@users.noreply.github.com>`
  to a commit only when the owner reviewed that diff and said so; never on
  your own. `AI_POLICY.md` promises that this trailer means a human review.
- Security code (policies, sandbox, CSP, Tauri capabilities, extension
  manifests, netproxy, secrets, WIT, `tools.json`, `crates/forge`,
  `crates/transport/src/ws.rs`) needs a verdict from an independent reviewer
  agent (`.claude/agents/reviewer.md`, fresh context, not the author) before
  it lands. A human review is not required. The owner is asked only when a
  change weakens security (CSP, sandbox, permissions, secrets, network
  access) or falls under "Ask the owner only before" above; tightening
  security needs no ask. The reviewer's verdict does not earn a `Reviewed-by:`
  trailer.

## Test speed

The suite must stay fast; slow tests are bugs.

- Budgets are in `scripts/test-budgets.json`: a mean time per test for each
  suite (so adding tests needs no raise, slower tests fail) and a limit per
  test (run time,
  compilation excluded; Rust and UI count CPU time, so other agents' load on
  the machine does not fail them; e2e counts wall time on one Playwright
  worker, so tests do not slow each other down). `just test` fails on the
  Rust budget; `just ui-budget` and `just e2e-budget` fail on theirs.
  `just test` (UI) and `just e2e` only warn, as one run's sum depends on
  the machine. Each prints the five slowest tests. Raising a budget needs a
  human.
- Hard limits: Rust tests are killed after 3 s (`.config/nextest.toml`),
  Vitest after 1 s, Playwright after 10 s (15 s in WebKit, ~1.6x slower).
- No `sleep` or fixed waits: use fake clocks (`tokio::time::pause`,
  `vi.useFakeTimers`) and wait on conditions.
- A flaky test is a bug: find its cause and fix it, never skip, ignore or
  loosen it. CI retries a failed Rust test once and marks it FLAKY
  (`docs/testing.md`).
- Test logic at the lowest level that can catch the bug: unit tests first,
  integration tests for crate seams, e2e only for user-visible flows.
- Use fakes instead of real processes, network or agents. Share expensive
  setup (one daemon per e2e run, not per test).
- When you add tests, check the printed slowest list; if your tests are on it,
  make them faster before pushing.

## When to ask

Work autonomously within approved specs and ADRs. What needs the owner is
listed in "Acting without asking" above, plus UX choices that are costly to
reverse. For anything else, pick the most reasonable option, record it under
"Assumptions" in the commit message, and continue. Batch questions into one
message, give options and a recommendation, and keep working on independent
parts.

Features larger than a day start with a short spec in `docs/specs/` that a
human approves.
