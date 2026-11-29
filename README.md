# Ovra

A lightweight, agent-first IDE. Agents do the work in isolated git worktrees;
people set tasks, watch progress and approve results. Rust core, Tauri 2 shell,
Svelte 5 UI, and a headless mode that runs the same UI in a regular browser.

![Ovra workspace: file tree, editor and agent sessions](site/public/screenshots/workspace.png)

**Website and docs:** https://shelenhovskyi.github.io/ovra/

## Status

Pre-alpha. There are no releases yet: you build Ovra from source, and
things change from week to week. It is not ready for daily work. Try it,
break it and tell us what you think.

**What works today**

- **Tasks**: write what you want, pick how Claude works on it (in your
  folder, in a separate copy, split into parts, or read-only research),
  answer its questions, and keep or discard the result. Several tasks run
  at once (3 by default).
- **Safety**: three levels of how freely Claude may work, rules, a network
  allowlist, keys that agents use without seeing them, and an audit log of
  what agents did.
- **Code**: file tree, editor with language servers, search, git panel and
  terminal, one switch away from the tasks.
- **Extras, off until you turn them on**: several attempts at one task,
  tasks across repositories, scheduled tasks, a second opinion from Gemini
  CLI or Codex, a phone companion on your local network, and projects on
  other machines over SSH.

**Known limits**

- The agent sandbox works on **Linux** (bubblewrap, Landlock, seccomp). On
  **macOS** it is off until it has been checked on a real Mac, so agents
  there run without a sandbox and keep asking before every change. The
  **Windows** sandbox is in progress and has known gaps.
- Dev servers for agents, "Try it" and the agent's own browser run on
  Linux only for now.
- Gemini CLI and Codex support is early. The phone companion has not been
  tried on a real phone yet.

## Try it

You need Rust, Node.js 22, pnpm, [`just`](https://just.systems) and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). On Ubuntu,
`scripts/cloud-setup.sh` installs everything. Agents run through your own
installed [Claude Code](https://claude.com/claude-code) CLI, signed in with
your own account; Ovra never sees your sign-in.

```sh
pnpm install
just dev                 # the desktop app
just dev-headless        # or: core + UI in a browser, open the printed OVRA_URL
```

Then follow [Your first task in five minutes](docs/guide/first-task.md).
The whole [user guide](docs/guide/README.md) covers task modes, Safety, and
Keep and Undo.

To work on Ovra itself:

```sh
just test                # unit tests
just e2e                 # Playwright against headless mode
just lint                # everything CI lints
```

## How Ovra is built

Ovra is an IDE for working with agents, and it is built the same way. Most of
the code, tests and docs are written by Claude agents working in parallel,
each in its own git worktree. One human maintainer sets the tasks, makes the
architecture decisions, reviews the results and is responsible for what lands.
Agent commits are authored by Claude, so the history shows exactly that.

The process is public: the agents' rules in [`CLAUDE.md`](CLAUDE.md), the
decisions in [`docs/adr/`](docs/adr/), the agent roles in
[`.claude/agents/`](.claude/agents/) and UX reviews by persona agents in
[`docs/ux-reviews/`](docs/ux-reviews/). Every change passes the same automated
gates: tests with time budgets, end-to-end tests, a speed gate on a 100k-file
repository, lints, license and architecture checks. More in
[AI_POLICY.md](AI_POLICY.md).

## Privacy

No telemetry, no accounts, no Ovra servers. AI requests go from your own
`claude` CLI to Anthropic under your account. Any future telemetry will be
opt-in. Details in [PRIVACY.md](PRIVACY.md).

## Contributing

Bug reports, fixes and docs are welcome; please discuss features first in
[Discussions](https://github.com/shelenhovskyi/ovra/discussions). See
[CONTRIBUTING.md](CONTRIBUTING.md), the [Code of Conduct](CODE_OF_CONDUCT.md)
and [GOVERNANCE.md](GOVERNANCE.md). Report vulnerabilities privately as
described in [SECURITY.md](SECURITY.md).

## License

Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
