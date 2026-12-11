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
  `@extra`); `just e2e-extra` runs the optional timing-dependent specs,
  `just e2e-journeys` only the flows that must never break.
- `just e2e-webkit` - the same e2e specs in WebKit, the macOS app's engine
  (CI runs it); run it when a change touches scrolling, selection, keys or
  the clipboard.
- `just e2e-budget` - the e2e time budget, on one worker (~110 s); run it in
  test-speed work and when adding many e2e tests.
- `just ui-budget` - the UI test budget, each test's median of three runs;
  run it in test-speed work and when adding many UI tests.
- `just soak` - rounds of fake agent sessions, then memory and work at
  rest; outside the gate (`docs/testing.md`, "Soak").
- `just lint` - everything CI lints, including cargo-deny and knip.
- `just fuzz <target> [seconds]` - a fuzz target of `fuzz/` (nightly Rust,
  cargo-fuzz); outside the gate and budgets.
- `just clean-old --now` - remove Rust build output unused for a week
  (`check` and `test` do it once a day).
- `just dev-headless` - core + UI in a browser, no Tauri.
- `just ctl <command>` - drive the Ovra app running on this computer
  (`docs/agents/driving-the-app.md`).

Land work with `just ship`: it rebases on `dev`, runs `just gate` (only what
the change reaches) and pushes to `dev`; never push to `main` yourself. CI
runs the full suite (`just test && just e2e && just lint`) and the time
budgets on each batch of pushes to `dev`, and `main` moves by fast-forward to
the newest `dev` commit that passed it (`docs/testing.md`). Run the full
suite locally only when CI is red on your change or the owner asks.

## Read before you touch

These pages hold the long form; read the one that matches your change.

- A crate or area you have not worked in, a new crate or service, a
  dependency between crates: `docs/agents/layout.md`.
- A file outside your task's area, a shared hot spot (root `Cargo.toml`,
  the protocol, the service traits, the workspace state, the command types,
  CI workflows) or a lockfile: `docs/agents/parallel-work.md`.
- How Ovra starts, configures or reads an agent (`crates/agent-runtime`,
  `crates/acp-client`, accounts, usage, sign-in, session settings):
  `docs/agents/claude-cli.md`.
- Any test, a failing or slow test: `docs/testing.md`.
- The person's running Ovra, from their computer:
  `docs/agents/driving-the-app.md`.

The core never calls the OS itself: a new OS-facing feature is a trait under
`crates/services/src/`, a fake, and a real implementation in its own crate.

## Acting without asking

The owner should not have to confirm routine steps. Do these yourself:

- Add a dependency named in the task plan, or any dependency under a
  permissive license (MIT, Apache-2.0, BSD, ISC, Zlib, CC0, Unlicense,
  MPL-2.0). `cargo deny check` enforces the license list.
- Make the small cross-area changes `docs/agents/parallel-work.md` allows.
- Commit and land on `dev` (`just ship`).

Ask the owner only before:

- adding a dependency under a copyleft license (GPL, LGPL, AGPL, SSPL, ...);
- weakening security: CSP, Tauri capabilities, sandbox, netproxy, secrets,
  extension permissions, headless-mode access checks;
- deleting user data, rewriting history or force-pushing;
- changing the architecture: a new ADR or deviating from one, a new crate
  boundary, or a cross-crate, WIT or MCP API change other areas depend on.

## Claude CLI rules (ADR 0006)

Never bundle, download or install `claude`, never read or pass on its
credentials, never call Anthropic's API with them, and run the binary
unmodified. The whole list: `docs/agents/claude-cli.md`.

## Rules

- Keep `ui/src/lib/protocol/` in sync with `crates/protocol/src/`;
  method and event names are namespaced `<domain>.<name>`.
- Fix a bug at its root cause, even when that costs more time than a spot
  fix (owner, 2026-12-11). Find why the wrong state can happen at all and
  fix it where it is made (one source of truth, a structured value instead
  of re-parsed text, one rule instead of two copies); never patch only the
  place the symptom shows. Say the root cause in the commit message, and
  add a test that fails on the cause, not only on the symptom.
- Every behaviour change comes with a test that fails when the change is
  reverted, with its expectations written out, through real code and the
  module's seams (no private state, no test-only exports, no pinned copy or
  constants, no asserting only that a fake was called): the full bar is in
  `docs/testing.md`, "What a test must be". Use fake agents and fake
  sandboxes, never real ones. Use `insta` snapshots for structured output.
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
  when PRs are used, their sections are Summary, Assumptions, Testing. A
  `feat`, `fix`, `perf` or `refactor` commit body has a `Performance:` line
  (what it does to speed, or "none" and why) and a `Risk:` line (what could
  break and how to back it out); the commit-msg hook checks it.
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

Slow tests are bugs. Budgets are a mean per test (`scripts/test-budgets.json`);
Rust tests are killed after 3 s, Vitest after 1 s, Playwright after 10 s. No
`sleep` or fixed waits: fake clocks and waits on conditions. A flaky test is
a bug: find its cause, never skip, ignore or loosen it. Details:
`docs/testing.md`.

## When to ask

Work autonomously within approved specs and ADRs. What needs the owner is
listed in "Acting without asking" above, plus UX choices that are costly to
reverse. For anything else, pick the most reasonable option, record it under
"Assumptions" in the commit message, and continue. Batch questions into one
message, give options and a recommendation, and keep working on independent
parts.

Features larger than a day start with a short spec in `docs/specs/` that a
human approves.
